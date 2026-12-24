//! Inline link completion, link editing and link context actions.

use super::*;
/// Dismiss the inline `[text](...)` destination suggestion popup.
pub(crate) fn hide_inline_link_completion(ui: &AppWindow, shared: &Shared) {
    let had = shared.wysiwyg.borrow_mut().inline_link.take().is_some();
    if had || shared.inline_link_model.row_count() > 0 {
        shared.inline_link_model.set_vec(Vec::new());
    }
    ui.set_inline_link_cursor(0);
}
pub(crate) fn inline_link_visible(shared: &Shared) -> bool {
    shared
        .wysiwyg
        .borrow()
        .inline_link
        .as_ref()
        .is_some_and(|completion| !completion.choices().is_empty())
}
pub(crate) fn first_linkable(entries: &[LinkHeadingEntry]) -> i32 {
    entries.iter().position(|entry| entry.linkable).unwrap_or(0) as i32
}
pub(crate) fn link_heading_entry(
    heading: &analysis::HeadingAnchor,
    prefix: &str,
) -> LinkHeadingEntry {
    LinkHeadingEntry {
        text: heading.text.as_str().into(),
        destination: format!("{prefix}#{}", heading.id).into(),
        level: i32::from(heading.level),
        directory: false,
        linkable: true,
    }
}
pub(crate) fn link_candidate_for_path(
    path: PathBuf,
    is_dir: bool,
    from_dir: Option<&Path>,
    show_folder_notes: bool,
) -> Option<FileCandidate> {
    if is_dir {
        if !path.is_dir() || path.file_name().and_then(|name| name.to_str()).is_none() {
            return None;
        }
    } else if !path.is_file()
        || path.file_name().and_then(|name| name.to_str()).is_none()
        || (!show_folder_notes && folder_tree::folder_node_for_document(&path).is_some())
    {
        return None;
    }
    let raw = from_dir
        .and_then(|directory| local_path::relative_path_text(directory, &path))
        .unwrap_or_else(|| path.to_string_lossy().replace('\\', "/"));
    let destination = if is_dir {
        format!("{}/", local_path::encode_destination(&raw))
    } else {
        local_path::encode_destination(&raw)
    };
    let title = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| node_title::node_title(name, is_dir))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| raw.clone());
    let absolute = path.to_string_lossy().replace('\\', "/");
    let haystack = format!("{raw} {title}").to_lowercase();
    let linkable = true;
    Some(FileCandidate {
        path,
        entry: LinkHeadingEntry {
            text: title.into(),
            destination: destination.into(),
            level: 1,
            directory: is_dir,
            linkable,
        },
        haystack,
        absolute: absolute.to_lowercase(),
    })
}
/// Collect local Markdown files that can be linked from the active document.
///
/// Sources are the open workspace (recursively, bounded), the current document
/// directory when no workspace is open, all open tabs, and recent files. Open
/// tabs win by path identity, so an unsaved virtual note is not suggested
/// unless it exists on disk.
pub(crate) fn link_file_candidates(
    shared: &Shared,
    document_path: Option<&Path>,
) -> Vec<FileCandidate> {
    let mut paths: Vec<(PathBuf, bool)> = Vec::new();
    let workspace_root = shared.folder.borrow().root().map(Path::to_path_buf);
    if let Some(root) = workspace_root.as_deref() {
        paths.extend(folder_tree::collect_link_entries(
            root,
            MAX_LINK_FILE_CANDIDATES,
        ));
    }
    if let Some(directory) = document_path.and_then(Path::parent)
        && workspace_root
            .as_deref()
            .is_none_or(|root| !paths::is_within(directory, root))
    {
        paths.extend(folder_tree::collect_link_entries(
            directory,
            MAX_LINK_FILE_CANDIDATES,
        ));
    }
    {
        let tabs = shared.tabs.borrow();
        for tab in tabs.tabs() {
            if let Some(path) = tab.controller().path() {
                paths.push((path.to_path_buf(), false));
            }
        }
        paths.extend(
            tabs.recent_files()
                .iter()
                .cloned()
                .map(|path| (path, false)),
        );
    }

    let show_folder_notes = shared.settings.borrow().workspace.show_folder_notes;
    let current_key = document_path.map(paths::path_key);
    let current_dir_key = document_path.and_then(Path::parent).map(paths::path_key);
    let from_dir = document_path.and_then(Path::parent);
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for (path, is_dir) in paths {
        let key = paths::path_key(&path);
        if (is_dir && current_dir_key.as_ref() == Some(&key))
            || (!is_dir && current_key.as_ref() == Some(&key))
            || !seen.insert(key)
        {
            continue;
        }
        if let Some(candidate) = link_candidate_for_path(path, is_dir, from_dir, show_folder_notes)
        {
            candidates.push(candidate);
        }
    }
    candidates.sort_by_key(|candidate| {
        (
            !candidate.entry.directory,
            candidate.entry.destination.to_lowercase(),
        )
    });
    candidates
}
/// Resolve a query ending in `/` to the directory whose **direct** Markdown
/// files should be listed. Relative paths are resolved against the active
/// document so `../` means the parent directory.
pub(crate) fn file_query_directory(document_path: Option<&Path>, query: &str) -> Option<PathBuf> {
    let normalized = query.replace('\\', "/");
    if !normalized.ends_with('/') {
        return None;
    }
    let trimmed = normalized.trim_end_matches('/');
    if trimmed.is_empty() {
        return normalized.starts_with('/').then(|| PathBuf::from("/"));
    }
    let directory = PathBuf::from(trimmed);
    if directory.is_absolute() {
        return Some(local_path::normalize_lexical(&directory));
    }
    let base = document_path?.parent()?;
    Some(local_path::normalize_lexical(&base.join(directory)))
}
pub(crate) fn filter_file_candidates(
    candidates: &[FileCandidate],
    query: &str,
    document_path: Option<&Path>,
) -> Vec<LinkHeadingEntry> {
    let query = local_path::percent_decode(query).unwrap_or_else(|| query.to_owned());
    let normalized = query.replace('\\', "/");
    let directory = file_query_directory(document_path, &normalized);
    let query = normalized
        .strip_prefix("./")
        .unwrap_or(&normalized)
        .to_lowercase();
    if let Some(directory) = directory {
        let directory = paths::path_key(&directory);
        return candidates
            .iter()
            .filter(|candidate| {
                candidate
                    .path
                    .parent()
                    .is_some_and(|parent| paths::path_key(parent) == directory)
            })
            .take(MAX_LINK_FILE_SUGGESTIONS)
            .map(|candidate| candidate.entry.clone())
            .collect();
    }
    let absolute_query = query.starts_with('/') || local_path::is_windows_drive_path(&query);
    candidates
        .iter()
        .filter(|candidate| {
            query.is_empty()
                || if absolute_query {
                    candidate.absolute.contains(&query)
                } else {
                    candidate.haystack.contains(&query)
                }
        })
        .take(MAX_LINK_FILE_SUGGESTIONS)
        .map(|candidate| candidate.entry.clone())
        .collect()
}
/// Add direct files from a directory query (`../`, `notes/`, ...) to the
/// candidate cache so later typing in that directory still has suggestions.
pub(crate) fn add_directory_candidates(
    document_path: Option<&Path>,
    query: &str,
    show_folder_notes: bool,
    candidates: &mut Vec<FileCandidate>,
) {
    let query = local_path::percent_decode(query).unwrap_or_else(|| query.to_owned());
    let Some(directory) = file_query_directory(document_path, &query) else {
        return;
    };
    let from_dir = document_path.and_then(Path::parent);
    let current_key = document_path.map(paths::path_key);
    let current_dir_key = document_path.and_then(Path::parent).map(paths::path_key);
    let mut seen: HashSet<PathBuf> = candidates
        .iter()
        .map(|candidate| paths::path_key(&candidate.path))
        .collect();
    for (path, is_dir) in
        folder_tree::collect_link_entries_in_dir(&directory, MAX_LINK_FILE_CANDIDATES)
    {
        let key = paths::path_key(&path);
        if (is_dir && current_dir_key.as_ref() == Some(&key))
            || (!is_dir && current_key.as_ref() == Some(&key))
            || !seen.insert(key)
        {
            continue;
        }
        if let Some(candidate) = link_candidate_for_path(path, is_dir, from_dir, show_folder_notes)
        {
            candidates.push(candidate);
        }
    }
    candidates.sort_by_key(|candidate| {
        (
            !candidate.entry.directory,
            candidate.entry.destination.to_lowercase(),
        )
    });
}
/// Resolve a manual link destination prefix to a heading-suggestion target.
///
/// `Some(None)` means the current document; `Some(Some(path))` means an
/// existing Markdown file; `None` means the prefix is not a usable local
/// Markdown target.
pub(crate) fn resolve_suggestion_target(
    document_path: Option<&Path>,
    path_part: &str,
) -> Option<Option<PathBuf>> {
    if path_part.is_empty() {
        return Some(None);
    }
    link_service::resolve_local_link(document_path, path_part)
        .ok()
        .map(|resolved| Some(resolved.path))
}
/// Load heading anchors for the current document or another Markdown file.
///
/// Open tabs win over disk so unsaved heading edits in another tab are
/// reflected immediately. Unreadable/invalid targets simply produce no
/// suggestions; opening the link still reports the normal typed error later.
pub(crate) fn headings_for_target(
    shared: &Shared,
    target: Option<&Path>,
) -> Option<Vec<analysis::HeadingAnchor>> {
    let tabs = shared.tabs.borrow();
    if let Some(path) = target {
        let key = paths::path_key(path);
        if let Some(tab) = tabs.tabs().iter().find(|tab| {
            tab.controller()
                .path()
                .is_some_and(|path| paths::path_key(path) == key)
        }) {
            return Some(analysis::heading_anchors(&markdown::parse(
                tab.controller().document().text(),
            )));
        }
    } else {
        return Some(analysis::heading_anchors(&markdown::parse(
            tabs.active().document().text(),
        )));
    }
    drop(tabs);
    let content = file_service::read(target?).ok()?;
    Some(analysis::heading_anchors(&markdown::parse(&content.text)))
}
/// Refresh inline destination suggestions from the current caret.
///
/// Links and images share the same local file/directory suggestions. For a
/// link destination, the prefix before `#` selects a heading source: empty
/// means the current document, a local Markdown path means that target (open
/// tab first, then disk). Image destinations have no heading fragments, so
/// they never show the heading list. Headings are captured once per
/// target/completion session; typing only filters the captured list.
pub(crate) fn refresh_inline_link_completion(ui: &AppWindow, shared: &Shared) {
    // Keep the source borrowed for the whole scan: copying a 10 MB document on
    // every typed character would defeat the incremental edit path.
    let tabs = shared.tabs.borrow();
    let controller = tabs.active();
    let source = controller.document().text();
    let cursor = controller.cursor();
    let selection = controller.selection();
    if controller.view_mode() != ViewMode::Wysiwyg || !selection.is_empty() {
        drop(tabs);
        hide_inline_link_completion(ui, shared);
        return;
    }
    let Some(destination_at) = markdown::inline_destination_at(source, cursor) else {
        drop(tabs);
        hide_inline_link_completion(ui, shared);
        return;
    };
    let range = destination_at.range;
    let image = destination_at.image;
    let destination = source.get(range.clone()).unwrap_or_default();
    if destination.is_empty() {
        drop(tabs);
        hide_inline_link_completion(ui, shared);
        return;
    }
    let blocked = {
        let state = shared.wysiwyg.borrow();
        if state.preedit_active {
            true
        } else if let Some(layout) = state.layout.as_ref() {
            let row = layout.row(layout.row_for_offset(cursor));
            row.readonly
                || row
                    .spans
                    .iter()
                    .any(|span| span.code && span.range.start <= cursor && cursor <= span.range.end)
        } else {
            true
        }
    };
    if blocked {
        drop(tabs);
        hide_inline_link_completion(ui, shared);
        return;
    }
    let document_path = controller.path().map(Path::to_path_buf);
    let (path_part, fragment) = markdown::split_fragment(destination);
    let entries = if !image && fragment.is_some() {
        let hash = range.start + path_part.len();
        if cursor <= hash {
            drop(tabs);
            hide_inline_link_completion(ui, shared);
            return;
        }
        let Some(target) = resolve_suggestion_target(document_path.as_deref(), path_part) else {
            drop(tabs);
            hide_inline_link_completion(ui, shared);
            return;
        };
        let raw_query = source
            .get(hash + 1..cursor.min(range.end))
            .unwrap_or_default();
        let query =
            link_service::decode_fragment(raw_query).unwrap_or_else(|_| raw_query.to_owned());
        let cached = {
            let mut state = shared.wysiwyg.borrow_mut();
            match state.inline_link.take() {
                Some(InlineLinkCompletion::Headings {
                    target: cached_target,
                    headings,
                    ..
                }) if cached_target == target => Some(headings),
                _ => None,
            }
        };
        let headings = match cached {
            Some(headings) => headings,
            None => {
                let Some(headings) = headings_for_target(shared, target.as_deref()) else {
                    drop(tabs);
                    hide_inline_link_completion(ui, shared);
                    return;
                };
                headings
            }
        };
        let choices: Vec<LinkHeadingEntry> = headings
            .iter()
            .filter(|heading| analysis::heading_matches(heading, &query))
            .map(|heading| link_heading_entry(heading, path_part))
            .collect();
        let entries = choices.clone();
        shared.wysiwyg.borrow_mut().inline_link = Some(InlineLinkCompletion::Headings {
            replace: range,
            target,
            headings,
            choices,
        });
        entries
    } else {
        if !markdown::classify_link(destination)
            .is_some_and(|target| target.kind == LinkKind::Local)
        {
            drop(tabs);
            hide_inline_link_completion(ui, shared);
            return;
        }
        let raw_query = source
            .get(range.start..cursor.min(range.end))
            .unwrap_or(destination);
        let cached = {
            let mut state = shared.wysiwyg.borrow_mut();
            match state.inline_link.take() {
                Some(InlineLinkCompletion::Files { candidates, .. }) => Some(candidates),
                _ => None,
            }
        };
        let mut candidates =
            cached.unwrap_or_else(|| link_file_candidates(shared, document_path.as_deref()));
        let show_folder_notes = shared.settings.borrow().workspace.show_folder_notes;
        add_directory_candidates(
            document_path.as_deref(),
            raw_query,
            show_folder_notes,
            &mut candidates,
        );
        let choices = filter_file_candidates(&candidates, raw_query, document_path.as_deref());
        let entries = choices.clone();
        shared.wysiwyg.borrow_mut().inline_link = Some(InlineLinkCompletion::Files {
            replace: range,
            candidates,
            choices,
        });
        entries
    };
    drop(tabs);
    let first = first_linkable(&entries);
    shared.inline_link_model.set_vec(entries);
    ui.set_inline_link_cursor(first);
}
pub(crate) fn move_inline_link_cursor(ui: &AppWindow, shared: &Shared, delta: i32) {
    let choices = {
        let state = shared.wysiwyg.borrow();
        state
            .inline_link
            .as_ref()
            .map_or_else(Vec::new, |completion| completion.choices().to_vec())
    };
    if choices.is_empty() {
        return;
    }
    let mut next = ui
        .get_inline_link_cursor()
        .clamp(0, choices.len() as i32 - 1);
    loop {
        next += delta;
        if next < 0 || next >= choices.len() as i32 {
            return;
        }
        if choices[next as usize].linkable {
            ui.set_inline_link_cursor(next);
            return;
        }
    }
}
/// Apply one inline completion row. The destination token is replaced while
/// the surrounding `[text](` / `)` and optional title remain untouched.
pub(crate) fn apply_inline_link_completion(ui: &AppWindow, shared: &Shared, index: i32) {
    let (range, destination, directory) = {
        let state = shared.wysiwyg.borrow();
        let Some(completion) = state.inline_link.as_ref() else {
            return;
        };
        let Some(entry) = completion.choices().get(index.max(0) as usize).cloned() else {
            return;
        };
        if !entry.linkable {
            return;
        }
        (
            completion.replace(),
            entry.destination.to_string(),
            entry.directory,
        )
    };
    let cursor_after = range.start + destination.len();
    apply_range(ui, shared, range, &destination, cursor_after, cursor_after);
    if !directory {
        hide_inline_link_completion(ui, shared);
    }
    ui.invoke_focus_hidden();
}
/// Open a classified link. External links keep the protocol whitelist and
/// confirmation dialog; local Markdown links are resolved by the app layer and
/// opened as a tab without a confirmation prompt. Local and anchor fragments
/// jump to the generated heading anchor after the target document loads.
pub(crate) fn open_link(ui: &AppWindow, shared: &Shared, target: &LinkTarget) {
    match target.kind {
        LinkKind::External => match shared.tabs.borrow_mut().request_link(&target.destination) {
            chainnote::app::editor_controller::LinkDecision::Confirm => {
                ui.set_link_url(target.destination.as_ref().into());
                ui.set_link_visible(true);
                ui.invoke_focus_link();
            }
            chainnote::app::editor_controller::LinkDecision::Rejected => {
                super::super::refresh_ui_status(ui, shared);
            }
        },
        LinkKind::Local => {
            let document_path = shared.tabs.borrow().path().map(Path::to_path_buf);
            match link_service::resolve_target(document_path.as_deref(), target) {
                Ok(resolved) => {
                    let force_source = !node_title::is_markdown_path(&resolved.path);
                    super::super::open_node_path_at(
                        ui,
                        shared,
                        &resolved.path,
                        false,
                        resolved.fragment.as_deref(),
                        force_source,
                    )
                }
                Err(error) => {
                    super::super::set_transient_error(ui, shared, error.user_message());
                    ui.invoke_focus_editor();
                }
            }
        }
        LinkKind::Anchor => {
            let raw = target.fragment.as_deref().unwrap_or_default();
            match link_service::decode_fragment(raw) {
                Ok(fragment) => super::super::jump_to_anchor(ui, shared, &fragment),
                Err(error) => {
                    super::super::set_transient_error(ui, shared, error.user_message());
                    ui.invoke_focus_editor();
                }
            }
        }
    }
}
/// Prefill and show the link dialog from the current selection/link.
pub(crate) fn prepare_link_edit(ui: &AppWindow, shared: &Shared) {
    hide_inline_link_completion(ui, shared);
    if shared.tabs.borrow().is_read_only() {
        return;
    }
    let (selection, cursor, source) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            controller.document().text().to_owned(),
        )
    };
    let mut text = source.get(selection.clone()).unwrap_or_default().to_owned();
    let mut url = String::new();
    if text.is_empty()
        && let Some(range) = wysiwyg::link_source_range(&source, cursor)
        && let Some(link_source) = source.get(range.clone())
        && let Some(close) = link_source.find("](")
    {
        text = link_source
            .strip_prefix('[')
            .and_then(|rest| rest.get(..close.saturating_sub(1)))
            .unwrap_or_default()
            .to_owned();
        url = link_source
            .get(close + 2..link_source.len().saturating_sub(1))
            .unwrap_or_default()
            .to_owned();
    }
    if url.is_empty()
        && let Some(link) = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| layout.link_at(cursor))
                .map(|target| target.destination.to_string())
        }
    {
        url = link;
    }
    let insert_placeholder = text.is_empty() && url.is_empty();
    if insert_placeholder {
        text = i18n::tr("Link text").to_owned();
    }
    ui.set_link_edit_text(text.as_str().into());
    ui.set_link_edit_url(url.as_str().into());
    shared.link_headings_ready.set(false);
    *shared.link_file_candidates.borrow_mut() = None;
    ui.set_link_edit_visible(true);
    refresh_link_heading_suggestions(ui, shared, &url);
    if insert_placeholder {
        ui.invoke_focus_link_text();
    } else {
        ui.invoke_focus_link_edit();
    }
}
/// Show current-document heading suggestions while the address field is an
/// anchor-only destination (`#...`). The heading list is captured when the
/// dialog opens, so typing only filters an in-memory vector.
pub(crate) fn refresh_link_heading_suggestions(ui: &AppWindow, shared: &Shared, url: &str) {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        shared.link_heading_model.set_vec(Vec::new());
        ui.set_link_heading_visible(false);
        ui.set_link_heading_selected(0);
        return;
    }
    let (path_part, fragment) = markdown::split_fragment(trimmed);
    if let Some(raw) = fragment {
        // Fragment present: suggest headings from the current or target file.
        let Ok(query) = link_service::decode_fragment(raw) else {
            shared.link_heading_model.set_vec(Vec::new());
            ui.set_link_heading_visible(false);
            ui.set_link_heading_selected(0);
            return;
        };
        let document_path = shared.tabs.borrow().path().map(Path::to_path_buf);
        let Some(target) = resolve_suggestion_target(document_path.as_deref(), path_part) else {
            shared.link_heading_model.set_vec(Vec::new());
            ui.set_link_heading_visible(false);
            ui.set_link_heading_selected(0);
            return;
        };
        let cache_hit =
            shared.link_headings_ready.get() && *shared.link_heading_target.borrow() == target;
        let headings = if cache_hit {
            shared.link_headings.borrow().clone()
        } else {
            let Some(headings) = headings_for_target(shared, target.as_deref()) else {
                shared.link_heading_model.set_vec(Vec::new());
                ui.set_link_heading_visible(false);
                ui.set_link_heading_selected(0);
                return;
            };
            *shared.link_headings.borrow_mut() = headings.clone();
            *shared.link_heading_target.borrow_mut() = target;
            shared.link_headings_ready.set(true);
            headings
        };
        let entries: Vec<LinkHeadingEntry> = headings
            .iter()
            .filter(|heading| analysis::heading_matches(heading, &query))
            .map(|heading| link_heading_entry(heading, path_part))
            .collect();
        let first = first_linkable(&entries);
        let visible = !entries.is_empty();
        shared.link_heading_model.set_vec(entries);
        ui.set_link_heading_visible(visible);
        ui.set_link_heading_selected(first);
        return;
    }

    // No fragment: suggest local Markdown files for the path being typed.
    if !markdown::classify_link(trimmed).is_some_and(|target| target.kind == LinkKind::Local) {
        shared.link_heading_model.set_vec(Vec::new());
        ui.set_link_heading_visible(false);
        ui.set_link_heading_selected(0);
        return;
    }
    let document_path = shared.tabs.borrow().path().map(Path::to_path_buf);
    if shared.link_file_candidates.borrow().is_none() {
        let candidates = link_file_candidates(shared, document_path.as_deref());
        *shared.link_file_candidates.borrow_mut() = Some(candidates);
    }
    let entries = {
        let mut candidates = shared.link_file_candidates.borrow_mut();
        candidates.as_mut().map_or_else(Vec::new, |candidates| {
            let show_folder_notes = shared.settings.borrow().workspace.show_folder_notes;
            add_directory_candidates(
                document_path.as_deref(),
                trimmed,
                show_folder_notes,
                candidates,
            );
            filter_file_candidates(candidates, trimmed, document_path.as_deref())
        })
    };
    let first = first_linkable(&entries);
    let visible = !entries.is_empty();
    shared.link_heading_model.set_vec(entries);
    ui.set_link_heading_visible(visible);
    ui.set_link_heading_selected(first);
}
/// Move the link-dialog suggestion cursor, skipping visible non-Markdown files.
pub(crate) fn move_link_heading(ui: &AppWindow, shared: &Shared, delta: i32) {
    let len = shared.link_heading_model.row_count();
    if len == 0 {
        return;
    }
    let mut next = ui.get_link_heading_selected().clamp(0, len as i32 - 1);
    loop {
        next += delta;
        if next < 0 || next >= len as i32 {
            return;
        }
        if shared
            .link_heading_model
            .row_data(next as usize)
            .is_some_and(|entry| entry.linkable)
        {
            ui.set_link_heading_selected(next);
            return;
        }
    }
}
/// Choose a heading/file/directory suggestion in the link dialog.
///
/// A directory keeps the popup open and refreshes it to that directory; a file
/// or heading completes the link and closes the popup.
pub(crate) fn choose_link_heading(ui: &AppWindow, shared: &Shared, index: i32) {
    let Some(entry) = shared.link_heading_model.row_data(index.max(0) as usize) else {
        return;
    };
    if !entry.linkable {
        return;
    }
    let destination = entry.destination.to_string();
    ui.set_link_edit_url(destination.as_str().into());
    if entry.directory {
        refresh_link_heading_suggestions(ui, shared, &destination);
    } else {
        ui.set_link_heading_visible(false);
    }
    ui.invoke_focus_link_edit();
}
/// Apply the link dialog and close it.
pub(crate) fn confirm_link_edit(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_read_only() {
        ui.set_link_edit_visible(false);
        ui.set_link_heading_visible(false);
        return;
    }
    let text = ui.get_link_edit_text().to_string();
    let url = ui.get_link_edit_url().to_string();
    if !selection_editable(shared) {
        ui.set_link_edit_visible(false);
        ui.set_link_heading_visible(false);
        shared.tabs.borrow_mut().set_error(readonly_block_error());
        super::super::refresh_ui_status(ui, shared);
        return;
    }
    ui.set_link_edit_visible(false);
    ui.set_link_heading_visible(false);
    let changed = shared.tabs.borrow_mut().apply_link(&text, &url);
    if changed {
        super::super::after_edit(ui, shared);
    } else {
        super::super::refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
    }
}
pub(crate) fn cancel_link_edit(ui: &AppWindow) {
    ui.set_link_edit_visible(false);
    ui.set_link_heading_visible(false);
    ui.invoke_focus_editor();
}
/// Open the link captured by the right-click, not the caret's link.
pub(crate) fn open_link_from_menu(ui: &AppWindow, shared: &Shared) {
    let link = current_context_target(shared).and_then(|target| target.link);
    close_context_menu(ui);
    if let Some(link) = link {
        open_link(ui, shared, &link);
    }
}
/// Copy the destination of the link captured by the right-click.
pub(crate) fn copy_link_from_menu(ui: &AppWindow, shared: &Shared) {
    let destination = current_context_target(shared).and_then(|target| target.link);
    close_context_menu(ui);
    if let Some(target) = destination {
        set_clipboard_text(&target.destination);
    }
    sync_caret_preserving_viewport(ui, shared);
    super::super::refresh_ui_status(ui, shared);
    ui.invoke_focus_hidden();
}
/// Prefill the link dialog for the link captured by the right-click.
pub(crate) fn edit_link_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared).map(|target| target.offset);
    close_context_menu(ui);
    let Some(offset) = offset else {
        return;
    };
    shared.tabs.borrow_mut().update_cursor(offset, offset);
    finish_pointer_click(ui, shared);
    prepare_link_edit(ui, shared);
}
/// Remove one link's Markdown syntax while keeping its text.
pub(crate) fn remove_link_from_menu(ui: &AppWindow, shared: &Shared) {
    let edit = current_context_target(shared).and_then(|target| {
        let controller = shared.tabs.borrow();
        wysiwyg::remove_link(controller.document().text(), target.offset)
    });
    close_context_menu(ui);
    let Some(edit) = edit else {
        ui.invoke_focus_hidden();
        return;
    };
    apply_range(
        ui,
        shared,
        edit.range,
        &edit.replacement,
        edit.cursor_after,
        edit.anchor_after,
    );
    ui.invoke_focus_hidden();
}
