//! Linux IME connection, event handling and candidate presentation.

#[cfg(target_os = "linux")]
use super::*;
#[cfg(target_os = "linux")]
pub(crate) struct LinuxImeState {
    pub(crate) client: RefCell<Option<Fcitx5Ime>>,
    pub(crate) queue: ImeEventQueue,
    pub(crate) timer_running: Cell<bool>,
    pub(crate) last_rect: Cell<Option<CursorRect>>,
    pub(crate) emitting_commit: Cell<bool>,
    pub(crate) focused: Cell<bool>,
    /// fcitx5 has a composition that the editor has not committed/cancelled.
    pub(crate) composing: Cell<bool>,
    pub(crate) last_connect_attempt: Cell<Option<std::time::Instant>>,
    pub(crate) last_key_at: Cell<Option<std::time::Instant>>,
}
#[cfg(target_os = "linux")]
impl LinuxImeState {
    pub(crate) fn new() -> Self {
        Self {
            client: RefCell::new(None),
            queue: std::sync::Arc::new(Mutex::new(std::collections::VecDeque::new())),
            timer_running: Cell::new(false),
            last_rect: Cell::new(None),
            emitting_commit: Cell::new(false),
            focused: Cell::new(false),
            composing: Cell::new(false),
            last_connect_attempt: Cell::new(None),
            last_key_at: Cell::new(None),
        }
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn lock_ime_queue(
    shared: &Shared,
) -> std::sync::MutexGuard<'_, std::collections::VecDeque<ImeEvent>> {
    shared
        .ime
        .queue
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
#[cfg(target_os = "linux")]
pub(crate) fn install_linux_ime(ui: &AppWindow, shared: &Shared, timer: &Rc<Timer>) {
    // X11 has a working XIM path through winit; the client-side bridge is only
    // needed on Wayland, where KWin requires an extra virtual-keyboard backend
    // before it forwards `zwp_text_input_v3`.
    if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|display| display.is_empty()) {
        return;
    }
    // Do not add a competing input context when KWin (or another compositor)
    // already forwards text input to the session input method.
    if !linux_ime::bridge_needed() {
        return;
    }
    linux_ime_try_connect(shared);

    ui.on_editor_key_released({
        let shared = shared.clone();
        move |text, control, shift, alt| {
            linux_ime_release_key(&shared, text.as_str(), control, shift, alt);
        }
    });

    ui.on_hidden_focus_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        let timer = timer.clone();
        move |focused| {
            if focused {
                // Focus is claimed by the first key event: that proves the
                // window is active and avoids stealing fcitx5 from the
                // previously focused application at startup.
                return;
            }
            let Some(ui) = weak.upgrade() else {
                return;
            };
            linux_ime_blur(&ui, &shared, &timer);
        }
    });

    ui.on_ime_cursor_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |x, y, width, height| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            linux_ime_set_cursor(&ui, &shared, x, y, width, height);
        }
    });

    ui.on_ime_candidate_clicked({
        let shared = shared.clone();
        move |index| {
            if let Some(client) = shared.ime.client.borrow_mut().as_mut() {
                client.select_candidate(index);
            }
        }
    });
}
#[cfg(target_os = "linux")]
pub(crate) fn linux_ime_try_connect(shared: &Shared) {
    if shared.ime.client.borrow().is_some() {
        return;
    }
    let now = std::time::Instant::now();
    if let Some(last) = shared.ime.last_connect_attempt.get()
        && now.duration_since(last) < Duration::from_secs(2)
    {
        return;
    }
    shared.ime.last_connect_attempt.set(Some(now));
    if let Some(client) = Fcitx5Ime::connect(shared.ime.queue.clone()) {
        *shared.ime.client.borrow_mut() = Some(client);
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn linux_ime_process_key(
    ui: &AppWindow,
    shared: &Shared,
    timer: &Rc<Timer>,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    let Some(event) = linux_ime::key_event(text, control, shift, alt, false) else {
        return false;
    };
    if !shared.ime.focused.get() && !linux_ime_focus(ui, shared, timer) {
        return false;
    }
    shared.ime.last_key_at.set(Some(std::time::Instant::now()));
    if !shared.ime.timer_running.get() {
        arm_linux_ime_timer(ui, shared, timer);
    }
    let mut slot = shared.ime.client.borrow_mut();
    let Some(client) = slot.as_mut() else {
        return false;
    };
    if shared.ime.composing.get() && !shared.wysiwyg.borrow().preedit_active() {
        // The editor cancelled the visible composition (pointer click, mode
        // switch, rebuild) without a commit; drop the stale fcitx5 state so
        // this key starts a new composition at the current caret.
        client.reset();
        shared.ime.composing.set(false);
    }
    let consumed = client.process_key(event);
    if !client.is_focused() {
        shared.ime.focused.set(false);
    }
    consumed
}
#[cfg(target_os = "linux")]
pub(crate) fn linux_ime_focus(ui: &AppWindow, shared: &Shared, timer: &Rc<Timer>) -> bool {
    linux_ime_try_connect(shared);
    let mut slot = shared.ime.client.borrow_mut();
    let Some(client) = slot.as_mut() else {
        return false;
    };
    if let Some(rect) = shared.ime.last_rect.get() {
        client.set_cursor_rect(rect);
    }
    // `State` belongs to the previously focused application. Do not turn the
    // input method back on when the user explicitly disabled it there.
    let activate = client.state() != Some(1);
    if !client.focus_in(activate) {
        *slot = None;
        return false;
    }
    shared.ime.focused.set(true);
    arm_linux_ime_timer(ui, shared, timer);
    true
}
#[cfg(target_os = "linux")]
pub(crate) fn arm_linux_ime_timer(ui: &AppWindow, shared: &Shared, timer: &Rc<Timer>) {
    if shared.ime.timer_running.replace(true) {
        return;
    }
    let weak = ui.as_weak();
    let shared = shared.clone();
    let timer_weak = Rc::downgrade(timer);
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if lock_ime_queue(&shared).is_empty() {
                let idle = shared
                    .ime
                    .last_key_at
                    .get()
                    .is_none_or(|at| at.elapsed() >= Duration::from_millis(750));
                let composing = shared.wysiwyg.borrow().preedit_active();
                if !shared.ime.focused.get() || (idle && !composing) {
                    if let Some(timer) = timer_weak.upgrade() {
                        timer.stop();
                    }
                    shared.ime.timer_running.set(false);
                    return;
                }
            }
            linux_ime_drain(&ui, &shared);
        },
    );
}
#[cfg(target_os = "linux")]
pub(crate) fn linux_ime_blur(ui: &AppWindow, shared: &Shared, timer: &Rc<Timer>) {
    if !shared.ime.focused.replace(false) {
        return;
    }
    timer.stop();
    shared.ime.timer_running.set(false);
    if let Some(client) = shared.ime.client.borrow_mut().as_mut() {
        client.focus_out();
    }
    lock_ime_queue(shared).clear();
    shared.ime.composing.set(false);
    wysiwyg::handle_client_ime_preedit(ui, shared, "");
    linux_ime_show_candidates(ui, &[], -1);
}
#[cfg(target_os = "linux")]
pub(crate) fn linux_ime_set_cursor(
    ui: &AppWindow,
    shared: &Shared,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    let rect = CursorRect {
        x,
        y,
        width: width.max(1.0),
        height: height.max(1.0),
        scale: ui.window().scale_factor(),
    };
    if let Some(last) = shared.ime.last_rect.get()
        && (last.x - rect.x).abs() < 0.5
        && (last.y - rect.y).abs() < 0.5
        && (last.width - rect.width).abs() < 0.5
        && (last.height - rect.height).abs() < 0.5
        && (last.scale - rect.scale).abs() < 0.01
    {
        return;
    }
    shared.ime.last_rect.set(Some(rect));
    if let Some(client) = shared.ime.client.borrow_mut().as_mut() {
        client.set_cursor_rect(rect);
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn linux_ime_release_key(
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) {
    if !shared.ime.focused.get() {
        return;
    }
    let Some(event) = linux_ime::key_event(text, control, shift, alt, true) else {
        return;
    };
    let mut slot = shared.ime.client.borrow_mut();
    if let Some(client) = slot.as_mut() {
        let _ = client.process_key(event);
        if !client.is_focused() {
            shared.ime.focused.set(false);
        }
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn linux_ime_drain(ui: &AppWindow, shared: &Shared) {
    let events: Vec<ImeEvent> = {
        let mut queue = lock_ime_queue(shared);
        queue.drain(..).collect()
    };
    for event in events {
        match event {
            ImeEvent::Preedit(text) => {
                shared.ime.composing.set(!text.is_empty());
                if text.is_empty() {
                    linux_ime_show_candidates(ui, &[], -1);
                }
                wysiwyg::handle_client_ime_preedit(ui, shared, &text);
            }
            ImeEvent::Commit(text) => {
                shared.ime.composing.set(false);
                linux_ime_show_candidates(ui, &[], -1);
                if text.is_empty() {
                    continue;
                }
                if text.contains('\n') || text.chars().any(|ch| ch.is_control()) {
                    // The hidden input only accepts one line at a time; apply
                    // multi-line commits through the regular editor path.
                    wysiwyg::apply_client_ime_commit(ui, shared, &text);
                } else {
                    // Insert through Slint's hidden input so the existing
                    // `edited` pipeline applies the commit with its selection,
                    // table and preview handling.
                    shared.ime.emitting_commit.set(true);
                    ui.window()
                        .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
                    shared.ime.emitting_commit.set(false);
                }
            }
            ImeEvent::Delete { .. } => {
                // fcitx5's pinyin commits are self-contained. Surrounding-text
                // deletion is not advertised beyond the negotiated minimum.
            }
            ImeEvent::Candidates { items, cursor } => {
                linux_ime_show_candidates(ui, &items, cursor);
            }
            ImeEvent::FocusLost => {
                shared.ime.focused.set(false);
                shared.ime.composing.set(false);
                wysiwyg::handle_client_ime_preedit(ui, shared, "");
                linux_ime_show_candidates(ui, &[], -1);
            }
        }
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn linux_ime_show_candidates(ui: &AppWindow, items: &[(String, String)], cursor: i32) {
    if items.is_empty() {
        ui.set_ime_candidates(ModelRc::new(VecModel::<ImeCandidate>::default()));
        ui.set_ime_candidate_cursor(-1);
        return;
    }
    let entries: Vec<ImeCandidate> = items
        .iter()
        .map(|(label, text)| ImeCandidate {
            label: label.as_str().into(),
            text: text.as_str().into(),
        })
        .collect();
    ui.set_ime_candidates(ModelRc::new(VecModel::from(entries)));
    ui.set_ime_candidate_cursor(cursor.clamp(-1, items.len() as i32 - 1));
}
