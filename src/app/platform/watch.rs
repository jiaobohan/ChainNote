//! OS-backed change notifications for one saved document path.
//!
//! The watcher follows the file's parent directory (non-recursively) instead
//! of the file itself so atomic replacement (`write temp + rename`) keeps
//! producing events on Linux and Windows. Only events that can affect the
//! target file name (or the watched directory itself) are forwarded.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use notify::{Config, Event, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use thiserror::Error;

/// Why a file watch could not be created.
#[derive(Debug, Error)]
pub enum WatchError {
    #[error("path has no file name: {0}")]
    MissingFileName(PathBuf),
    #[error("path has no parent directory: {0}")]
    MissingParent(PathBuf),
    #[error("could not create a file watcher: {0}")]
    Create(#[source] notify::Error),
    #[error("could not watch {path}: {source}")]
    Watch {
        path: PathBuf,
        #[source]
        source: notify::Error,
    },
}

/// An active directory watch. Dropping it stops event delivery.
pub struct FileWatch {
    _watcher: RecommendedWatcher,
}

/// Watch `path` for external modifications and invoke `on_event` on a
/// background thread for relevant notifications.
///
/// The callback must be cheap and must not touch UI state directly.
pub fn watch_file(
    path: &Path,
    on_event: impl Fn() + Send + Sync + 'static,
) -> Result<FileWatch, WatchError> {
    let file_name = path
        .file_name()
        .map(OsStr::to_os_string)
        .ok_or_else(|| WatchError::MissingFileName(path.to_path_buf()))?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| WatchError::MissingParent(path.to_path_buf()))?;
    let watched_parent = parent.to_path_buf();
    let callback = Arc::new(on_event);
    let handler_callback = Arc::clone(&callback);
    let handler_file_name = file_name.clone();
    let handler_parent = watched_parent.clone();
    let handler = move |result: notify::Result<Event>| match result {
        Ok(event) => {
            if event_relevant(&event, &handler_parent, &handler_file_name) {
                handler_callback();
            }
        }
        // A watcher error can mean the watched directory disappeared or the
        // backend overflowed. Treat it as a hint to recheck once; the app
        // layer debounces and falls back to metadata/content checks.
        Err(_) => handler_callback(),
    };
    let config = Config::default().with_event_kinds(EventKindMask::CORE);
    let mut watcher = RecommendedWatcher::new(handler, config).map_err(WatchError::Create)?;
    watcher
        .watch(parent, RecursiveMode::NonRecursive)
        .map_err(|source| WatchError::Watch {
            path: parent.to_path_buf(),
            source,
        })?;
    Ok(FileWatch { _watcher: watcher })
}

fn event_relevant(event: &Event, watched_parent: &Path, target_name: &OsStr) -> bool {
    if event.paths.is_empty() {
        return true;
    }
    event.paths.iter().any(|path| {
        path == watched_parent
            || path
                .file_name()
                .is_some_and(|name| file_name_matches(name, target_name))
    })
}

#[cfg(windows)]
fn file_name_matches(candidate: &OsStr, target: &OsStr) -> bool {
    if candidate == target {
        return true;
    }
    match (candidate.to_str(), target.to_str()) {
        (Some(candidate), Some(target)) => candidate.eq_ignore_ascii_case(target),
        _ => false,
    }
}

#[cfg(not(windows))]
fn file_name_matches(candidate: &OsStr, target: &OsStr) -> bool {
    candidate == target
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn wait_for_signal(receiver: &mpsc::Receiver<()>) {
        receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("file watch event");
    }

    #[test]
    fn watch_reports_modify_replace_delete_and_recreate() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("note.md");
        std::fs::write(&path, "one\n").unwrap();
        let (sender, receiver) = mpsc::channel();
        let _watch = watch_file(&path, move || {
            let _ = sender.send(());
        })
        .expect("watch starts");

        std::fs::write(&path, "two\n").unwrap();
        wait_for_signal(&receiver);

        let temporary = directory.path().join("note.tmp");
        std::fs::write(&temporary, "three\n").unwrap();
        std::fs::rename(&temporary, &path).unwrap();
        wait_for_signal(&receiver);

        std::fs::remove_file(&path).unwrap();
        wait_for_signal(&receiver);

        std::fs::write(&path, "four\n").unwrap();
        wait_for_signal(&receiver);
    }

    #[test]
    fn watch_ignores_sibling_files() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("note.md");
        std::fs::write(&path, "one\n").unwrap();
        let (sender, receiver) = mpsc::channel();
        let _watch = watch_file(&path, move || {
            let _ = sender.send(());
        })
        .expect("watch starts");

        std::fs::write(directory.path().join("other.md"), "ignored\n").unwrap();
        assert!(
            receiver.recv_timeout(Duration::from_millis(400)).is_err(),
            "unrelated sibling writes must not trigger the target watch"
        );
    }

    #[test]
    fn watch_fails_with_typed_error_for_missing_parent() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("missing").join("note.md");
        let error = watch_file(&path, || {}).err().expect("watch must fail");
        assert!(matches!(
            error,
            WatchError::Watch { .. } | WatchError::Create(_)
        ));
    }
}
