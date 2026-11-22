//! Client-side fcitx5 input method bridge for Wayland.
//!
//! On Wayland the compositor is responsible for connecting `zwp_text_input_v3`
//! clients with the active input method. KWin only does that when its virtual
//! keyboard backend (`fcitx5-wayland-launcher`) is configured, so a native
//! winit/Slint window otherwise receives no preedit or commit events even
//! though fcitx5 is running for Qt/GTK applications.
//!
//! This module talks to the fcitx5 D-Bus input-context API directly, the same
//! API used by fcitx5's own Qt/GTK client libraries. It therefore needs no
//! compositor or desktop configuration beyond a running fcitx5.
//!
//! The API lives behind `/org/freedesktop/portal/inputmethod` and is provided
//! by fcitx5's D-Bus frontend (5.1.x). All calls are best-effort: when fcitx5
//! is absent or too old the bridge is disabled and the caller keeps using the
//! platform input method.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{OwnedObjectPath, Type};

use thiserror::Error;

const SERVICE: &str = "org.fcitx.Fcitx5";
const CONTROLLER_PATH: &str = "/controller";
const CONTROLLER_INTERFACE: &str = "org.fcitx.Fcitx.Controller1";
const INPUT_METHOD_PATH: &str = "/org/freedesktop/portal/inputmethod";
const INPUT_METHOD_INTERFACE: &str = "org.fcitx.Fcitx.InputMethod1";
const INPUT_CONTEXT_INTERFACE: &str = "org.fcitx.Fcitx.InputContext1";

/// Capability flags understood by the fcitx5 D-Bus frontend.
///
/// This is the Qt client's `0xe001800072` with the legacy
/// `ClientSideInputPanel` flag (1 << 4) cleared. The newer client-side panel
/// flag (1 << 39) stays set because ChainNote renders the candidate list
/// itself; clearing it would make fcitx5 open a separate candidate window
/// whose Wayland positioning we cannot control. Preedit, surrounding text and
/// relative-rect flags remain enabled.
const SUPPORTED_CAPABILITIES: u64 = 0x1ffffffffff;
const CAPABILITIES: u64 = 0xe001800062;

/// X11 modifier mask bits used by fcitx5's key event API.
pub const XKB_SHIFT_MASK: u32 = 1 << 0;
pub const XKB_CONTROL_MASK: u32 = 1 << 2;
pub const XKB_MOD1_MASK: u32 = 1 << 3;

#[derive(Debug, Error)]
pub enum ImeError {
    #[error("D-Bus failure: {0}")]
    Dbus(#[from] zbus::Error),
    #[error("missing fcitx5 input context")]
    NoContext,
}

/// One key event in the format fcitx5's input context expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    /// X11 keysym.
    pub keysym: u32,
    /// X11 keycode. Slint does not expose it; zero is accepted by fcitx5 and
    /// keeps the keysym authoritative.
    pub keycode: u32,
    /// XKB modifier state.
    pub state: u32,
    pub is_release: bool,
}

/// Events emitted by an input context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeEvent {
    /// The composition text changed. An empty string ends the composition.
    Preedit(String),
    /// Committed text. This is the only event that modifies the document.
    Commit(String),
    /// Client-side candidate panel contents: `(label, text)` rows and the
    /// highlighted row.
    Candidates {
        items: Vec<(String, String)>,
        cursor: i32,
    },
    /// fcitx5 asks the client to delete text around the caret.
    Delete { offset: i32, count: u32 },
    /// Another input context took focus; the next key must re-focus.
    FocusLost,
}

/// Caret rectangle in window coordinates (logical pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Window scale factor for `SetCursorRectV2`.
    pub scale: f32,
}

/// Shared queue between the D-Bus signal thread and the UI event loop.
pub type EventQueue = Arc<Mutex<VecDeque<ImeEvent>>>;

fn lock_or_recover<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether this session needs the client-side bridge: KWin is running but has
/// no configured input-method/virtual-keyboard backend. Other compositors route
/// text input themselves, so they must keep the platform path.
pub fn bridge_needed() -> bool {
    let Ok(connection) = Connection::session() else {
        return false;
    };
    kwin_missing_input_method(&connection)
}

/// Connection to fcitx5's input method service.
pub struct Fcitx5Ime {
    connection: Option<Connection>,
    context: Option<OwnedObjectPath>,
    /// Path of the live context, shared with the signal thread.
    current_context: Arc<Mutex<Option<OwnedObjectPath>>>,
    cursor: CursorRect,
    focused: bool,
}

impl Fcitx5Ime {
    /// Connect to the session bus and check that fcitx5 owns its service.
    ///
    /// Returns `None` when the desktop is not using fcitx5, in which case the
    /// caller should keep the platform input method.
    pub fn connect(events: EventQueue) -> Option<Self> {
        let connection = Connection::session().ok()?;
        if !service_available(&connection) || !kwin_missing_input_method(&connection) {
            return None;
        }
        let current_context = Arc::new(Mutex::new(None));
        spawn_signal_thread(&connection, events.clone(), current_context.clone());
        Some(Self {
            connection: Some(connection),
            context: None,
            current_context,
            cursor: CursorRect {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 20.0,
                scale: 1.0,
            },
            focused: false,
        })
    }

    /// Whether the bridge still has a usable connection.
    pub fn is_usable(&self) -> bool {
        self.connection.is_some()
    }

    /// Whether the input context still owns fcitx5 focus.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Read the fcitx5 active/inactive state before stealing focus.
    ///
    /// 0 means there was no focused input context, 1 means the user disabled
    /// the input method and 2 means it was active.
    pub fn state(&self) -> Option<i32> {
        let reply = self.call_controller("State", &()).ok()?;
        reply.body().deserialize::<i32>().ok()
    }

    /// Create/reuse the input context, announce the caret and focus it.
    ///
    /// `activate` mirrors the state of the previously focused application so
    /// a deliberately disabled fcitx5 stays disabled.
    pub fn focus_in(&mut self, activate: bool) -> bool {
        if !self.ensure_context() {
            return false;
        }
        let _ = self.set_capabilities();
        let _ = self.send_cursor_rect();
        if self.call_context("FocusIn", &()).is_err() {
            self.invalidate();
            return false;
        }
        // Mirror the state of the previously focused application. A new input
        // context starts with the keyboard layout, so an explicit Deactivate
        // is needed to keep a deliberately disabled fcitx5 disabled.
        let _ = self.call_controller(if activate { "Activate" } else { "Deactivate" }, &());
        self.focused = true;
        true
    }

    /// Announce that the editor no longer owns fcitx5.
    pub fn focus_out(&mut self) {
        if self.focused {
            let _ = self.call_context("FocusOut", &());
            self.focused = false;
        }
    }

    /// Drop the composition without committing it.
    pub fn reset(&mut self) {
        let _ = self.call_context("Reset", &());
    }

    /// Update the caret rectangle used to place the candidate window.
    pub fn set_cursor_rect(&mut self, cursor: CursorRect) {
        self.cursor = cursor;
        if self.focused {
            let _ = self.send_cursor_rect();
        }
    }

    /// Forward one key event. Returns `true` when fcitx5 consumed the key and
    /// the editor must not process it as text.
    pub fn process_key(&mut self, event: KeyEvent) -> bool {
        if !self.focused {
            return false;
        }
        let (keysym, keycode, state, is_release) =
            (event.keysym, event.keycode, event.state, event.is_release);
        let reply = match self.call_context(
            "ProcessKeyEvent",
            &(keysym, keycode, state, is_release, 0u32),
        ) {
            Ok(reply) => reply,
            Err(_) => {
                self.invalidate();
                return false;
            }
        };
        reply.body().deserialize::<bool>().unwrap_or(false)
    }

    /// Select a candidate in the client-side panel, if fcitx5 is using one.
    pub fn select_candidate(&mut self, index: i32) {
        let _ = self.call_context("SelectCandidate", &(index,));
    }

    fn ensure_context(&mut self) -> bool {
        if self.context.is_some() {
            return true;
        }
        let Some(connection) = self.connection.as_ref() else {
            return false;
        };
        let args = vec![
            ("program".to_owned(), "chainnote".to_owned()),
            ("display".to_owned(), "wayland:".to_owned()),
        ];
        let reply = match connection.call_method(
            Some(SERVICE),
            INPUT_METHOD_PATH,
            Some(INPUT_METHOD_INTERFACE),
            "CreateInputContext",
            &(args,),
        ) {
            Ok(reply) => reply,
            Err(_) => return false,
        };
        let (context, _token) = match reply.body().deserialize::<(OwnedObjectPath, Vec<u8>)>() {
            Ok(parsed) => parsed,
            Err(_) => return false,
        };
        *lock_or_recover(&self.current_context) = Some(context.clone());
        self.context = Some(context);
        true
    }

    fn invalidate(&mut self) {
        self.focused = false;
        self.context = None;
        *lock_or_recover(&self.current_context) = None;
    }

    fn set_capabilities(&self) -> Result<(), ImeError> {
        self.call_context("SetSupportedCapability", &(SUPPORTED_CAPABILITIES,))?;
        self.call_context("SetCapability", &(CAPABILITIES,))?;
        Ok(())
    }

    fn send_cursor_rect(&self) -> Result<(), ImeError> {
        let cursor = self.cursor;
        let (x, y, width, height) = (
            cursor.x.round() as i32,
            cursor.y.round() as i32,
            cursor.width.round().max(1.0) as i32,
            cursor.height.round().max(1.0) as i32,
        );
        // `SetCursorRectV2` is only available in newer fcitx5 releases; keep
        // the legacy call as a fallback for older services.
        if self
            .call_context(
                "SetCursorRectV2",
                &(x, y, width, height, f64::from(cursor.scale.max(0.1))),
            )
            .is_ok()
        {
            return Ok(());
        }
        self.call_context("SetCursorRect", &(x, y, width, height))?;
        Ok(())
    }

    fn call_controller<B>(&self, method: &str, body: &B) -> Result<zbus::Message, ImeError>
    where
        B: serde::Serialize + Type,
    {
        let Some(connection) = self.connection.as_ref() else {
            return Err(ImeError::NoContext);
        };
        Ok(connection.call_method(
            Some(SERVICE),
            CONTROLLER_PATH,
            Some(CONTROLLER_INTERFACE),
            method,
            body,
        )?)
    }

    fn call_context<B>(&self, method: &str, body: &B) -> Result<zbus::Message, ImeError>
    where
        B: serde::Serialize + Type,
    {
        let Some(context) = self.context.as_ref() else {
            return Err(ImeError::NoContext);
        };
        let Some(connection) = self.connection.as_ref() else {
            return Err(ImeError::NoContext);
        };
        Ok(connection.call_method(
            Some(SERVICE),
            context.as_str(),
            Some(INPUT_CONTEXT_INTERFACE),
            method,
            body,
        )?)
    }
}

impl Drop for Fcitx5Ime {
    fn drop(&mut self) {
        let _ = self.call_context("DestroyIC", &());
        // Closing the shared connection also stops the signal thread.
        if let Some(connection) = self.connection.take() {
            let _ = connection.close();
        }
    }
}

fn name_has_owner(connection: &Connection, name: &str) -> bool {
    let Ok(reply) = connection.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "NameHasOwner",
        &(name,),
    ) else {
        return false;
    };
    reply.body().deserialize::<bool>().unwrap_or(false)
}

fn service_available(connection: &Connection) -> bool {
    name_has_owner(connection, SERVICE)
}

/// KWin only forwards `zwp_text_input_v3` to an input method when its virtual
/// keyboard backend is configured. The client-side bridge is only needed when
/// KWin is running but that backend is unavailable; other compositors already
/// route text input themselves and must not get a second, competing context.
fn kwin_missing_input_method(connection: &Connection) -> bool {
    if !name_has_owner(connection, "org.kde.KWin") {
        return false;
    }
    let reply = connection.call_method(
        Some("org.kde.KWin"),
        "/VirtualKeyboard",
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &("org.kde.kwin.VirtualKeyboard", "available"),
    );
    let Ok(reply) = reply else {
        // An older/renamed KWin interface still means the compositor exists
        // but has no discoverable backend; prefer making input work.
        return true;
    };
    let Ok(value) = reply.body().deserialize::<zbus::zvariant::OwnedValue>() else {
        return true;
    };
    !value.downcast_ref::<bool>().unwrap_or(false)
}

fn spawn_signal_thread(
    connection: &Connection,
    events: EventQueue,
    current_context: Arc<Mutex<Option<OwnedObjectPath>>>,
) {
    let rule = match MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(SERVICE)
        .and_then(|builder| builder.interface(INPUT_CONTEXT_INTERFACE))
        .map(|builder| builder.build())
    {
        Ok(rule) => rule,
        Err(_) => return,
    };
    let mut iterator = match MessageIterator::for_match_rule(rule, connection, Some(64)) {
        Ok(iterator) => iterator,
        Err(_) => return,
    };
    let connection = connection.clone();
    std::thread::Builder::new()
        .name("fcitx5-ime".to_owned())
        .spawn(move || {
            for message in iterator.by_ref() {
                let Ok(message) = message else {
                    break;
                };
                let header = message.header();
                let Some(member) = header.member().map(|member| member.as_str()) else {
                    continue;
                };
                let path = header.path();
                let ours = {
                    let current = lock_or_recover(&current_context);
                    current.as_ref().is_some_and(|current| {
                        path.is_some_and(|path| path.as_str() == current.as_str())
                    })
                };
                if !ours {
                    continue;
                }
                let event = match member {
                    "CommitString" => message
                        .body()
                        .deserialize::<String>()
                        .ok()
                        .map(ImeEvent::Commit),
                    "UpdateFormattedPreedit" => message
                        .body()
                        .deserialize::<(Vec<(String, i32)>, i32)>()
                        .ok()
                        .map(|(segments, _)| {
                            ImeEvent::Preedit(segments.into_iter().map(|(text, _)| text).collect())
                        }),
                    "DeleteSurroundingText" => message
                        .body()
                        .deserialize::<(i32, u32)>()
                        .ok()
                        .map(|(offset, count)| ImeEvent::Delete { offset, count }),
                    "UpdateClientSideUI" => message
                        .body()
                        .deserialize::<(
                            Vec<(String, i32)>,
                            i32,
                            Vec<(String, i32)>,
                            Vec<(String, i32)>,
                            Vec<(String, String)>,
                            i32,
                            i32,
                            bool,
                            bool,
                        )>()
                        .ok()
                        .map(
                            |(_, _, _, _, items, cursor, _, _, _)| ImeEvent::Candidates {
                                items,
                                cursor,
                            },
                        ),
                    "NotifyFocusOut" => Some(ImeEvent::FocusLost),
                    _ => None,
                };
                if let Some(event) = event {
                    lock_or_recover(&events).push_back(event);
                }
            }
            // The connection is only kept alive by this clone from here on.
            drop(connection);
        })
        .ok();
}

/// Convert a Slint key event into an fcitx5 key event.
///
/// Slint reports printable keys as their text and special keys as private-use
/// code points. fcitx5 expects X11 keysyms. Uppercase ASCII letters are lowered
/// and flagged with Shift so layouts and input methods see the physical key;
/// other Unicode text uses the X11 Unicode keysym range.
pub fn key_event(
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
    is_release: bool,
) -> Option<KeyEvent> {
    let character = text.chars().next()?;
    if text.chars().count() != 1 {
        return None;
    }
    let mut state = 0;
    if shift {
        state |= XKB_SHIFT_MASK;
    }
    if control {
        state |= XKB_CONTROL_MASK;
    }
    if alt {
        state |= XKB_MOD1_MASK;
    }
    let (keysym, state) = match character {
        '\u{0008}' => (0xff08, state),
        '\u{0009}' => (0xff09, state),
        '\u{000a}' => (0xff0d, state),
        '\u{001b}' => (0xff1b, state),
        '\u{007f}' => (0xffff, state),
        '\u{0010}' => (0xffe1, state),
        '\u{0011}' => (0xffe3, state),
        '\u{0012}' => (0xffe9, state),
        '\u{0013}' => (0xff7e, state),
        '\u{0014}' => (0xffe5, state),
        '\u{0015}' => (0xffe2, state),
        '\u{0016}' => (0xffe4, state),
        '\u{0017}' => (0xffeb, state),
        '\u{0018}' => (0xffec, state),
        '\u{0019}' => (0xfe20, state),
        '\u{0020}' => (0x0020, state),
        '\u{f700}' => (0xff52, state),
        '\u{f701}' => (0xff54, state),
        '\u{f702}' => (0xff51, state),
        '\u{f703}' => (0xff53, state),
        '\u{f727}' => (0xff63, state),
        '\u{f729}' => (0xff50, state),
        '\u{f72b}' => (0xff57, state),
        '\u{f72c}' => (0xff55, state),
        '\u{f72d}' => (0xff56, state),
        '\u{f735}' => (0xff67, state),
        'A'..='Z' => (
            u32::from(character.to_ascii_lowercase()),
            state | XKB_SHIFT_MASK,
        ),
        character if character.is_ascii() => (u32::from(character), state),
        character => (0x0100_0000 | u32::from(character), state),
    };
    Some(KeyEvent {
        keysym,
        keycode: 0,
        state,
        is_release,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_text_and_modifiers() {
        let key = key_event("a", false, false, false, false).unwrap();
        assert_eq!(key.keysym, u32::from('a'));
        assert_eq!(key.state, 0);

        let key = key_event("A", false, true, false, false).unwrap();
        assert_eq!(key.keysym, u32::from('a'));
        assert_eq!(key.state, XKB_SHIFT_MASK);

        let key = key_event(" ", true, false, false, false).unwrap();
        assert_eq!(key.keysym, 0x20);
        assert_eq!(key.state, XKB_CONTROL_MASK);

        let key = key_event("中", false, false, false, false).unwrap();
        assert_eq!(key.keysym, 0x0100_0000 | u32::from('中'));

        let key = key_event("a", false, false, false, true).unwrap();
        assert!(key.is_release);
    }

    #[test]
    fn maps_named_keys() {
        assert_eq!(
            key_event("\u{8}", false, false, false, false)
                .unwrap()
                .keysym,
            0xff08
        );
        assert_eq!(
            key_event("\u{000a}", false, false, false, false)
                .unwrap()
                .keysym,
            0xff0d
        );
        assert_eq!(
            key_event("\u{1b}", false, false, false, false)
                .unwrap()
                .keysym,
            0xff1b
        );
        assert_eq!(
            key_event("\u{f702}", false, false, false, false)
                .unwrap()
                .keysym,
            0xff51
        );
        assert_eq!(
            key_event("\u{f72d}", false, false, false, false)
                .unwrap()
                .keysym,
            0xff56
        );
    }

    #[test]
    fn rejects_multi_character_and_empty_text() {
        assert!(key_event("", false, false, false, false).is_none());
        assert!(key_event("ab", false, false, false, false).is_none());
    }
}
