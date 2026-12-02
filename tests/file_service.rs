use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use chainnote::Document;
use chainnote::app::file_service::{self, FileError, SaveContent, SaveError};
use chainnote::core::document::LineEnding;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("files")
        .join(name)
}

fn directory_file_names(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn assert_no_temporary_files(path: &Path) {
    let names = directory_file_names(path);
    assert!(
        !names.iter().any(|name| name.starts_with(".chainnote-tmp-")),
        "temporary files left behind: {names:?}"
    );
}

struct ReadOnlyGuard {
    path: PathBuf,
    original_permissions: fs::Permissions,
}

impl ReadOnlyGuard {
    fn new(path: &Path) -> Self {
        let original_permissions = fs::metadata(path).unwrap().permissions();
        let mut permissions = original_permissions.clone();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).unwrap();
        Self {
            path: path.to_path_buf(),
            original_permissions,
        }
    }
}

impl Drop for ReadOnlyGuard {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, self.original_permissions.clone());
    }
}

#[test]
fn reads_lf_fixture() {
    let content = file_service::read(&fixture("lf.md")).unwrap();
    assert_eq!(content.text, "first line\nsecond line\n");
    assert_eq!(content.line_ending, LineEnding::Lf);
    assert!(!content.has_bom);
    assert!(!content.mixed_line_endings);
}

#[test]
fn reads_crlf_fixture() {
    let content = file_service::read(&fixture("crlf.md")).unwrap();
    assert_eq!(content.text, "first line\nsecond line\n");
    assert_eq!(content.line_ending, LineEnding::Crlf);
    assert!(!content.has_bom);
    assert!(!content.mixed_line_endings);
}

#[test]
fn reads_bom_fixture_and_strips_only_the_leading_bom() {
    let content = file_service::read(&fixture("bom.md")).unwrap();
    assert_eq!(content.text, "bom line one\nbom line two\n");
    assert_eq!(content.line_ending, LineEnding::Lf);
    assert!(content.has_bom);
    assert!(!content.mixed_line_endings);
}

#[test]
fn reads_mixed_and_lone_cr_as_lf_with_mixed_flag() {
    let mixed = file_service::read(&fixture("mixed-endings.md")).unwrap();
    assert_eq!(mixed.text, "first\nsecond\nthird\n");
    assert_eq!(mixed.line_ending, LineEnding::Lf);
    assert!(mixed.mixed_line_endings);

    let lone_cr = file_service::read(&fixture("lone-cr.md")).unwrap();
    assert_eq!(lone_cr.text, "first\nsecond\n");
    assert_eq!(lone_cr.line_ending, LineEnding::Lf);
    assert!(lone_cr.mixed_line_endings);
}

#[test]
fn reads_empty_no_newline_and_unicode_fixtures() {
    let empty = file_service::read(&fixture("empty.md")).unwrap();
    assert_eq!(empty.text, "");
    assert_eq!(empty.line_ending, LineEnding::Lf);
    assert!(!empty.has_bom);
    assert!(!empty.mixed_line_endings);

    let single = file_service::read(&fixture("no-newline.md")).unwrap();
    assert_eq!(single.text, "single line");
    assert_eq!(single.line_ending, LineEnding::Lf);

    let unicode = file_service::read(&fixture("unicode.md")).unwrap();
    assert_eq!(
        unicode.text,
        "标题 Title\n中文 line with emoji 😀 and é\n组合 e\u{301}\n"
    );
}

#[test]
fn invalid_utf8_is_reported_with_byte_offset() {
    let error = file_service::read(&fixture("invalid-utf8.bin")).unwrap_err();
    match error {
        FileError::InvalidUtf8 {
            path,
            offset,
            error_len,
        } => {
            assert!(path.ends_with("invalid-utf8.bin"));
            assert_eq!(offset, 12);
            assert_eq!(error_len, Some(1));
        }
        other => panic!("expected InvalidUtf8, got {other:?}"),
    }
}

#[test]
fn missing_file_and_directory_are_typed() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing.md");
    assert!(matches!(
        file_service::read(&missing),
        Err(FileError::NotFound(_))
    ));
    assert!(matches!(
        file_service::read(directory.path()),
        Err(FileError::IsDirectory(_))
    ));
}

#[test]
fn round_trip_preserves_bytes_for_single_style_files() {
    let directory = tempfile::tempdir().unwrap();
    for name in [
        "empty.md",
        "lf.md",
        "crlf.md",
        "bom.md",
        "unicode.md",
        "no-newline.md",
    ] {
        let source = fixture(name);
        let content = file_service::read(&source).unwrap();
        let target = directory.path().join(name);
        file_service::write_atomic(&target, content_to_save(&content)).unwrap();
        assert_eq!(
            fs::read(&target).unwrap(),
            fs::read(&source).unwrap(),
            "{name} changed at the byte level"
        );
        assert_no_temporary_files(directory.path());
    }
}

#[test]
fn mixed_and_lone_cr_files_are_saved_as_lf() {
    let directory = tempfile::tempdir().unwrap();

    let mixed = file_service::read(&fixture("mixed-endings.md")).unwrap();
    let mixed_target = directory.path().join("mixed.md");
    file_service::write_atomic(&mixed_target, content_to_save(&mixed)).unwrap();
    assert_eq!(fs::read(&mixed_target).unwrap(), b"first\nsecond\nthird\n");

    let lone_cr = file_service::read(&fixture("lone-cr.md")).unwrap();
    let cr_target = directory.path().join("lone-cr.md");
    file_service::write_atomic(&cr_target, content_to_save(&lone_cr)).unwrap();
    assert_eq!(fs::read(&cr_target).unwrap(), b"first\nsecond\n");

    assert_no_temporary_files(directory.path());
}

fn content_to_save(content: &file_service::FileContent) -> SaveContent<'_> {
    SaveContent {
        text: &content.text,
        line_ending: content.line_ending,
        has_bom: content.has_bom,
    }
}

#[test]
fn atomic_save_replaces_existing_file_without_leaving_temporaries() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("notes.md");
    fs::write(&target, b"old contents").unwrap();

    file_service::write_atomic(
        &target,
        SaveContent {
            text: "new contents\n",
            line_ending: LineEnding::Lf,
            has_bom: false,
        },
    )
    .unwrap();

    assert_eq!(fs::read(&target).unwrap(), b"new contents\n");
    assert_eq!(
        directory_file_names(directory.path()),
        vec!["notes.md".to_owned()]
    );
}

#[test]
fn repeated_saves_do_not_leave_temporaries() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("notes.md");

    for version in 0..20 {
        let text = format!("version {version}\n");
        file_service::write_atomic(
            &target,
            SaveContent {
                text: &text,
                line_ending: LineEnding::Lf,
                has_bom: false,
            },
        )
        .unwrap();
        assert_eq!(fs::read(&target).unwrap(), text.as_bytes());
        assert_eq!(
            directory_file_names(directory.path()),
            vec!["notes.md".to_owned()]
        );
    }
}

#[test]
fn save_to_directory_fails_and_leaves_no_temporaries() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("target-directory");
    fs::create_dir(&target).unwrap();
    let before = directory_file_names(directory.path());

    let error = file_service::write_atomic(
        &target,
        SaveContent {
            text: "cannot save\n",
            line_ending: LineEnding::Lf,
            has_bom: false,
        },
    )
    .unwrap_err();

    assert!(matches!(error, FileError::IsDirectory(_)));
    assert!(target.is_dir());
    assert_eq!(directory_file_names(directory.path()), before);
}

#[test]
fn save_with_missing_parent_fails_without_creating_directories() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory
        .path()
        .join("missing")
        .join("sub")
        .join("notes.md");

    let error = file_service::write_atomic(
        &target,
        SaveContent {
            text: "cannot save\n",
            line_ending: LineEnding::Lf,
            has_bom: false,
        },
    )
    .unwrap_err();

    assert!(matches!(error, FileError::NotFound(_)));
    assert!(!target.parent().unwrap().exists());
    assert_no_temporary_files(directory.path());
}

#[test]
fn save_to_read_only_file_fails_and_keeps_original_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("read-only.md");
    fs::write(&target, b"original\n").unwrap();
    let _read_only = ReadOnlyGuard::new(&target);

    let error = file_service::write_atomic(
        &target,
        SaveContent {
            text: "changed\n",
            line_ending: LineEnding::Lf,
            has_bom: false,
        },
    )
    .unwrap_err();

    assert!(matches!(error, FileError::ReadOnly(_)));
    assert_eq!(fs::read(&target).unwrap(), b"original\n");
    assert_no_temporary_files(directory.path());
}

#[test]
fn unicode_and_space_paths_round_trip() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("中文 notes with spaces.md");
    file_service::write_atomic(
        &target,
        SaveContent {
            text: "你好 😀\n",
            line_ending: LineEnding::Lf,
            has_bom: false,
        },
    )
    .unwrap();

    let content = file_service::read(&target).unwrap();
    assert_eq!(content.text, "你好 😀\n");
    assert_eq!(content.line_ending, LineEnding::Lf);
    assert!(target.exists());
}

#[cfg(target_os = "linux")]
#[test]
fn non_utf8_path_round_trip_on_linux() {
    use std::os::unix::ffi::OsStringExt;

    let directory = tempfile::tempdir().unwrap();
    let target = directory
        .path()
        .join(OsString::from_vec(b"chainnote-\xff.md".to_vec()));

    file_service::write_atomic(
        &target,
        SaveContent {
            text: "non utf8 path\n",
            line_ending: LineEnding::Lf,
            has_bom: false,
        },
    )
    .unwrap();
    assert_eq!(file_service::read(&target).unwrap().text, "non utf8 path\n");
}

#[test]
fn document_and_file_service_round_trip_metadata() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("document.md");
    let source = file_service::read(&fixture("crlf.md")).unwrap();
    let mut document = Document::from_file(fixture("crlf.md"), source);

    assert!(document.replace_all("new first\nnew second\nnew third\n".to_owned()));
    assert!(document.is_dirty());

    file_service::write_atomic(&target, document.save_content()).unwrap();
    document.mark_saved_as(target.clone());
    assert!(!document.is_dirty());
    assert_eq!(document.path(), Some(target.as_path()));

    let reloaded = file_service::read(&target).unwrap();
    assert_eq!(reloaded.text, document.text());
    assert_eq!(reloaded.line_ending, LineEnding::Crlf);
    assert!(!reloaded.has_bom);
    assert!(!reloaded.mixed_line_endings);
    assert_eq!(
        fs::read(&target).unwrap(),
        b"new first\r\nnew second\r\nnew third\r\n"
    );
}

#[test]
fn document_state_is_unchanged_when_save_fails() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("document.md");
    fs::copy(fixture("lf.md"), &target).unwrap();
    let content = file_service::read(&target).unwrap();
    let mut document = Document::from_file(target.clone(), content);

    assert!(document.replace_all("changed\n".to_owned()));
    let revision_before = document.revision();
    let saved_revision_before = document.saved_revision();
    let bytes_before = fs::read(&target).unwrap();
    let _read_only = ReadOnlyGuard::new(&target);

    let error = file_service::write_atomic(&target, document.save_content()).unwrap_err();

    assert!(matches!(error, FileError::ReadOnly(_)));
    assert!(document.is_dirty());
    assert_eq!(document.revision(), revision_before);
    assert_eq!(document.saved_revision(), saved_revision_before);
    assert_eq!(fs::read(&target).unwrap(), bytes_before);
    assert_no_temporary_files(directory.path());
}

#[test]
fn unicode_file_name_keeps_path_as_os_string() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("笔记-😀.md");
    let os_name = target
        .file_name()
        .map(OsString::from)
        .expect("file name exists");
    assert_eq!(target.file_name(), Some(os_name.as_os_str()));
}

#[test]
fn save_document_without_path_returns_no_path_and_keeps_dirty() {
    let mut document = Document::untitled();
    assert!(document.replace_all("unsaved\n".to_owned()));

    let error = file_service::save_document(&mut document).unwrap_err();

    assert!(matches!(error, SaveError::NoPath));
    assert!(document.is_dirty());
    assert_eq!(document.path(), None);
    assert_eq!(document.revision(), 1);
}

#[test]
fn save_document_writes_current_path_and_marks_clean() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("document.md");
    fs::copy(fixture("crlf.md"), &target).unwrap();
    let mut document = Document::from_file(target.clone(), file_service::read(&target).unwrap());

    assert!(document.replace_all("saved first\nsaved second\n".to_owned()));
    file_service::save_document(&mut document).unwrap();

    assert!(!document.is_dirty());
    assert_eq!(document.saved_revision(), document.revision());
    assert_eq!(document.path(), Some(target.as_path()));
    assert_eq!(
        fs::read(&target).unwrap(),
        b"saved first\r\nsaved second\r\n"
    );
    assert_no_temporary_files(directory.path());
}

#[test]
fn save_document_as_updates_path_only_on_success() {
    let directory = tempfile::tempdir().unwrap();
    let original = directory.path().join("original.md");
    let destination = directory.path().join("saved-as.md");
    fs::copy(fixture("bom.md"), &original).unwrap();
    let mut document =
        Document::from_file(original.clone(), file_service::read(&original).unwrap());

    assert!(document.replace_all("new text\n".to_owned()));
    file_service::save_document_as(&mut document, &destination).unwrap();

    assert_eq!(document.path(), Some(destination.as_path()));
    assert!(!document.is_dirty());
    assert_eq!(
        fs::read(&original).unwrap(),
        fs::read(fixture("bom.md")).unwrap()
    );
    assert_eq!(fs::read(&destination).unwrap(), b"\xEF\xBB\xBFnew text\n");
    assert_no_temporary_files(directory.path());
}

#[test]
fn save_document_failure_keeps_path_and_dirty_state() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("read-only-save.md");
    fs::copy(fixture("lf.md"), &target).unwrap();
    let mut document = Document::from_file(target.clone(), file_service::read(&target).unwrap());
    assert!(document.replace_all("changed\n".to_owned()));
    let revision_before = document.revision();
    let saved_revision_before = document.saved_revision();
    let _read_only = ReadOnlyGuard::new(&target);

    let error = file_service::save_document(&mut document).unwrap_err();

    assert!(matches!(error, SaveError::File(FileError::ReadOnly(_))));
    assert!(document.is_dirty());
    assert_eq!(document.path(), Some(target.as_path()));
    assert_eq!(document.revision(), revision_before);
    assert_eq!(document.saved_revision(), saved_revision_before);
    assert_eq!(
        fs::read(&target).unwrap(),
        fs::read(fixture("lf.md")).unwrap()
    );
    assert_no_temporary_files(directory.path());
}

#[test]
fn save_document_as_failure_keeps_old_path_and_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let original = directory.path().join("original-save-as.md");
    let destination = directory.path().join("destination-is-a-directory");
    fs::copy(fixture("lf.md"), &original).unwrap();
    fs::create_dir(&destination).unwrap();
    let original_bytes = fs::read(&original).unwrap();
    let mut document =
        Document::from_file(original.clone(), file_service::read(&original).unwrap());
    assert!(document.replace_all("changed\n".to_owned()));

    let error = file_service::save_document_as(&mut document, &destination).unwrap_err();

    assert!(matches!(error, SaveError::File(FileError::IsDirectory(_))));
    assert!(document.is_dirty());
    assert_eq!(document.path(), Some(original.as_path()));
    assert_eq!(fs::read(&original).unwrap(), original_bytes);
    assert_no_temporary_files(directory.path());
}

#[test]
fn save_document_clears_mixed_line_ending_flag() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("mixed.md");
    fs::copy(fixture("mixed-endings.md"), &target).unwrap();
    let mut document = Document::from_file(target.clone(), file_service::read(&target).unwrap());
    assert!(document.mixed_line_endings());
    assert!(document.replace_all("normalized\ntext\n".to_owned()));

    file_service::save_document(&mut document).unwrap();

    assert!(!document.mixed_line_endings());
    assert!(!document.is_dirty());
    assert_eq!(fs::read(&target).unwrap(), b"normalized\ntext\n");
}

#[test]
fn saving_blank_text_does_not_create_a_folder_note() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    fs::create_dir(&folder).unwrap();
    let note = folder.join(".notes.md");
    let mut document = Document::empty_at(note.clone());

    file_service::save_document(&mut document).unwrap();

    assert!(!note.exists(), "an empty folder note must stay virtual");
    assert!(!document.is_dirty());
    assert_eq!(document.path(), Some(note.as_path()));
    assert_no_temporary_files(&folder);
}

#[test]
fn saving_blank_text_removes_an_existing_folder_note() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    fs::create_dir(&folder).unwrap();
    let note = folder.join(".notes.md");
    fs::write(&note, b"# Notes\n").unwrap();
    let mut document = Document::from_file(note.clone(), file_service::read(&note).unwrap());
    assert!(document.replace_all(" \n\t".to_owned()));

    file_service::save_document(&mut document).unwrap();

    assert!(!note.exists());
    assert!(!document.is_dirty());
    assert_eq!(document.path(), Some(note.as_path()));
    assert_no_temporary_files(&folder);
}

#[test]
fn saving_blank_text_to_a_regular_note_still_writes_the_file() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("ordinary.md");
    let mut document = Document::empty_at(target.clone());

    file_service::save_document(&mut document).unwrap();

    assert!(target.is_file());
    assert_eq!(fs::read(&target).unwrap(), b"");
}

#[test]
fn save_document_as_blank_text_removes_the_folder_note_target() {
    let directory = tempfile::tempdir().unwrap();
    let original = directory.path().join("original.md");
    fs::write(&original, b"original\n").unwrap();
    let folder = directory.path().join("notes");
    fs::create_dir(&folder).unwrap();
    let target = folder.join(".notes.md");
    fs::write(&target, b"old note\n").unwrap();
    let mut document =
        Document::from_file(original.clone(), file_service::read(&original).unwrap());
    assert!(document.replace_all(String::new()));

    file_service::save_document_as(&mut document, &target).unwrap();

    assert!(!target.exists());
    assert_eq!(fs::read(&original).unwrap(), b"original\n");
    assert!(!document.is_dirty());
    assert_eq!(document.path(), Some(target.as_path()));
}

#[test]
fn saving_blank_text_to_a_read_only_folder_note_keeps_the_file_and_dirty_state() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    fs::create_dir(&folder).unwrap();
    let note = folder.join(".notes.md");
    fs::write(&note, b"# Notes\n").unwrap();
    let mut document = Document::from_file(note.clone(), file_service::read(&note).unwrap());
    assert!(document.replace_all(String::new()));
    let saved_revision_before = document.saved_revision();
    let _read_only = ReadOnlyGuard::new(&note);

    let error = file_service::save_document(&mut document).unwrap_err();

    assert!(matches!(error, SaveError::File(FileError::ReadOnly(_))));
    assert!(document.is_dirty());
    assert_eq!(document.saved_revision(), saved_revision_before);
    assert_eq!(fs::read(&note).unwrap(), b"# Notes\n");
    assert_no_temporary_files(&folder);
}

#[test]
fn saving_blank_text_to_a_folder_note_in_a_missing_folder_fails() {
    let directory = tempfile::tempdir().unwrap();
    let note = directory.path().join("missing").join(".missing.md");
    let mut document = Document::empty_at(note.clone());

    let error = file_service::save_document(&mut document).unwrap_err();

    assert!(matches!(error, SaveError::File(FileError::NotFound(_))));
    assert!(!note.exists());
    assert_eq!(document.path(), Some(note.as_path()));
}
