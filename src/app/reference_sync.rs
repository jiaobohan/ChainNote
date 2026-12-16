//! Relative reference synchronization when a node changes location.
//!
//! The pure destination math lives here so disk rewrites (`file_ops`), open-tab
//! synchronization (`EditorController`) and tests share one implementation.
//! It never reads or writes files; callers supply the old and new document
//! paths after a promotion or demotion move.

use std::path::Path;

use crate::app::local_path;
use crate::app::platform::paths;
use crate::core::markdown::{self, DestinationEdit, DestinationToken, split_fragment};

/// Destination edits that keep relative targets valid after a document moves
/// from `old_path` to `new_path`.
///
/// `old_path` and `new_path` are the document file paths, so the base
/// directory changes from their parents. Editing is limited to relative local
/// paths: external URLs, anchors, absolute/UNC/device paths and destination
/// syntax the core parser does not expose are left untouched. Fragments keep
/// their original spelling; titles and angle brackets are outside the edited
/// range.
pub fn document_move_edits(source: &str, old_path: &Path, new_path: &Path) -> Vec<DestinationEdit> {
    let (Some(old_dir), Some(new_dir)) = (old_path.parent(), new_path.parent()) else {
        return Vec::new();
    };
    markdown::rewrite_destinations(source, |token| {
        rewrite_destination(token, old_dir, new_dir, old_path, new_path)
    })
}

/// Apply [`document_move_edits`] and return the rewritten text.
///
/// Returns `None` when no destination needs a new spelling.
pub fn apply_document_move_edits(source: &str, old_path: &Path, new_path: &Path) -> Option<String> {
    let edits = document_move_edits(source, old_path, new_path);
    markdown::apply_destination_edits(source, &edits)
}

fn rewrite_destination(
    token: &DestinationToken<'_>,
    old_dir: &Path,
    new_dir: &Path,
    old_note: &Path,
    new_note: &Path,
) -> Option<String> {
    let decoded = token.decoded.trim();
    if decoded.is_empty() {
        return None;
    }
    let (path_part, fragment) = split_fragment(decoded);
    if path_part.is_empty() {
        return None;
    }
    let decoded_path = local_path::percent_decode(path_part)?;
    if decoded_path.is_empty()
        || decoded_path.contains('\0')
        || decoded_path.chars().any(char::is_control)
    {
        return None;
    }
    if local_path::is_unc_or_device_path(&decoded_path)
        || local_path::looks_like_uri_scheme(&decoded_path)
        || local_path::is_windows_drive_path(&decoded_path)
        || decoded_path.starts_with('/')
        || decoded_path.starts_with('\\')
        || Path::new(&decoded_path).is_absolute()
    {
        return None;
    }

    let trailing_slash = decoded_path.ends_with(['/', '\\']);
    let target = local_path::normalize_lexical(&old_dir.join(Path::new(&decoded_path)));
    let target = if paths::path_key(&target) == paths::path_key(old_note) {
        new_note.to_path_buf()
    } else {
        target
    };
    let relative = if paths::path_key(new_dir) == paths::path_key(&target) {
        ".".to_owned()
    } else {
        local_path::relative_path_text(new_dir, &target)?
    };
    let mut replacement = local_path::encode_destination(&relative);
    if trailing_slash && !replacement.ends_with('/') {
        replacement.push('/');
    }
    if fragment.is_some() {
        replacement.push_str(&raw_fragment_suffix(token.raw)?);
    }
    (replacement != token.raw).then_some(replacement)
}

/// Raw `#fragment` suffix exactly as written in the destination token.
///
/// Returns `None` when the decoded destination has a fragment that is not a
/// literal unescaped `#` in the raw spelling (for example an escape or entity
/// that only became `#` after decoding); such destinations are left alone.
fn raw_fragment_suffix(raw: &str) -> Option<String> {
    let mut index = 0usize;
    while index < raw.len() {
        let character = raw.get(index..)?.chars().next()?;
        match character {
            '\\' => {
                index += 1;
                if let Some(next) = raw.get(index..).and_then(|rest| rest.chars().next()) {
                    index += next.len_utf8();
                }
            }
            '#' => return Some(raw.get(index..)?.to_owned()),
            _ => index += character.len_utf8(),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewrite(source: &str) -> String {
        apply_document_move_edits(
            source,
            Path::new("/workspace/topic.md"),
            Path::new("/workspace/topic/.topic.md"),
        )
        .unwrap_or_else(|| source.to_owned())
    }

    #[test]
    fn rewrites_relative_links_images_and_definitions_for_promotion() {
        let source = "\
[other](other.md)
[sibling](topic/existing.md)
[up](../shared.md \"Title\")
[space](my%20note.md#标题)
[angle](<my note.md> 'T')
![img](assets/a.png)
[self](topic.md)
[folder](topic/)
[same](topic/.topic.md)
https://example.com and [web](https://example.com/a.md)
[anchor](#标题) [abs](/abs.md) [drive](C:/notes/a.md) [unc](//server/a.md)
[code](inside.md)

[ref]: other.md \"R\"
";
        let rewritten = rewrite(source);
        assert!(rewritten.contains("[other](../other.md)"));
        assert!(rewritten.contains("[sibling](existing.md)"));
        assert!(rewritten.contains("[up](../../shared.md \"Title\")"));
        assert!(rewritten.contains("[space](../my%20note.md#标题)"));
        assert!(rewritten.contains("[angle](<../my%20note.md> 'T')"));
        assert!(rewritten.contains("![img](../assets/a.png)"));
        assert!(rewritten.contains("[self](.topic.md)"));
        assert!(rewritten.contains("[folder](./)"));
        assert!(rewritten.contains("[same](.topic.md)"));
        assert!(rewritten.contains("[web](https://example.com/a.md)"));
        assert!(rewritten.contains("[anchor](#标题)"));
        assert!(rewritten.contains("[abs](/abs.md)"));
        assert!(rewritten.contains("[drive](C:/notes/a.md)"));
        assert!(rewritten.contains("[unc](//server/a.md)"));
        assert!(rewritten.contains("[ref]: ../other.md \"R\""));
        assert!(rewritten.contains("[code](../inside.md)"));
    }

    #[test]
    fn markdown_markdown_source_maps_self_to_canonical_hidden_note() {
        let source = "[self](topic.markdown \"T\") [other](other.md)\n";
        let rewritten = apply_document_move_edits(
            source,
            Path::new("/workspace/topic.markdown"),
            Path::new("/workspace/topic/.topic.md"),
        )
        .expect("rewritten");
        assert_eq!(rewritten, "[self](.topic.md \"T\") [other](../other.md)\n");
    }

    #[test]
    fn skips_external_escaped_fragments_and_code_blocks() {
        let source = "\
[ext](https%3A//example.com/a.md)
[escaped](other.md\\#fragment)

```md
[code](other.md)
```

`[inline](other.md)`
";
        assert_eq!(rewrite(source), source);
    }

    #[test]
    fn returns_none_when_nothing_changes() {
        assert!(
            apply_document_move_edits(
                "# plain\n",
                Path::new("/workspace/topic.md"),
                Path::new("/workspace/topic/.topic.md")
            )
            .is_none()
        );
    }

    #[test]
    fn demotion_rewrites_references_back_to_the_parent_directory() {
        let source = "[other](../other.md) [sib](../shared.md#T) [child](child.md) [self](.topic.md) [folder](../) ![img](../assets/a.png)\n";
        let rewritten = apply_document_move_edits(
            source,
            Path::new("/workspace/topic/.topic.md"),
            Path::new("/workspace/topic.md"),
        )
        .expect("rewritten");
        assert_eq!(
            rewritten,
            "[other](other.md) [sib](shared.md#T) [child](topic/child.md) [self](topic.md) [folder](./) ![img](assets/a.png)\n"
        );
    }
}
