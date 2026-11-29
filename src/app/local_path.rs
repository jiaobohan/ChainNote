//! Pure local-path helpers shared by image and link resolution.
//!
//! Markdown destinations are URL-like: percent escapes are common and a single
//! drive-letter prefix must not be mistaken for a URI scheme. These helpers are
//! deliberately filesystem-free so `image_service` and `link_service` use the
//! same validation and encoding rules.

use std::path::{Component, Path, PathBuf};

/// Decode `%XX` bytes as UTF-8, leaving invalid escapes literal.
/// Non-UTF-8 decoded bytes are rejected by the caller as an unsafe path.
pub fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                out.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).ok()
}

/// Percent-encode ASCII characters that are unsafe in a bare Markdown
/// destination. Non-ASCII file-name text stays readable; [`percent_decode`]
/// restores the original bytes.
pub fn encode_destination(destination: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(destination.len());
    for ch in destination.chars() {
        if !ch.is_ascii() || ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~' | '/')
        {
            encoded.push(ch);
        } else {
            let byte = u8::try_from(ch).unwrap_or(b'?');
            encoded.push('%');
            encoded.push(HEX[usize::from(byte >> 4)] as char);
            encoded.push(HEX[usize::from(byte & 0x0f)] as char);
        }
    }
    encoded
}

/// Reject `//server/share`, `\\server\share` and device/verbatim prefixes.
pub fn is_unc_or_device_path(value: &str) -> bool {
    value.starts_with("//") || value.starts_with(r"\\") || is_windows_device_name(value)
}

/// Detect URI schemes while allowing a Windows drive absolute path.
///
/// `C:\tmp\a.png` and `C:/tmp/a.png` are local paths, while `file:` and any
/// other scheme are rejected. On non-Windows targets a drive path simply fails
/// the subsequent filesystem lookup. The scheme rule itself lives in
/// [`crate::core::markdown::has_uri_scheme`] so links and images cannot drift.
pub fn looks_like_uri_scheme(value: &str) -> bool {
    crate::core::markdown::has_uri_scheme(value)
}

/// Remove `.` and `..` components lexically without touching the filesystem.
///
/// Symlinks are intentionally not resolved: a link keeps the spelling the user
/// wrote while tab de-duplication still normalizes paths through
/// [`crate::app::platform::paths::path_key`].
pub fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if normalized.file_name().is_some() {
                    normalized.pop();
                } else if !path.is_absolute() {
                    normalized.push("..");
                }
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

/// Whether a destination is an absolute Windows drive path.
pub fn is_windows_drive_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

#[cfg(windows)]
fn is_windows_device_name(value: &str) -> bool {
    value.split(['\\', '/']).any(|component| {
        let stem = component
            .split('.')
            .next()
            .unwrap_or(component)
            .trim_end_matches([' ', '.']);
        matches!(
            stem.to_ascii_uppercase().as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
    })
}

#[cfg(not(windows))]
fn is_windows_device_name(_value: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encoding_and_decoding_round_trip() {
        for destination in [
            "assets/a.png",
            "notes/我的 图片.md",
            "notes/a#b(1).md",
            "C:/notes/a b.md",
            r"C:\notes\a.md",
        ] {
            let encoded = encode_destination(destination);
            assert_eq!(percent_decode(&encoded).as_deref(), Some(destination));
        }
    }

    #[test]
    fn invalid_percent_escapes_stay_literal() {
        assert_eq!(percent_decode("a%zzb").as_deref(), Some("a%zzb"));
        assert!(percent_decode("%FF").is_none());
    }

    #[test]
    fn lexical_normalization_keeps_roots_and_leading_parents() {
        assert_eq!(normalize_lexical(Path::new("a/../b")), PathBuf::from("b"));
        assert_eq!(
            normalize_lexical(Path::new("a/../../b")),
            PathBuf::from("../b")
        );
        assert_eq!(
            normalize_lexical(Path::new("./a/./b")),
            PathBuf::from("a/b")
        );
        assert_eq!(
            normalize_lexical(Path::new("/a/../../b")),
            PathBuf::from("/b")
        );
    }

    #[test]
    fn schemes_allow_drive_paths_but_reject_file_and_unc() {
        assert!(!looks_like_uri_scheme("C:/notes/a.md"));
        assert!(!looks_like_uri_scheme(r"C:\notes\a.md"));
        assert!(!looks_like_uri_scheme("notes/a.md"));
        assert!(looks_like_uri_scheme("file:///C:/notes/a.md"));
        assert!(looks_like_uri_scheme("javascript:alert(1)"));
        assert!(is_unc_or_device_path("//server/share/a.md"));
        assert!(is_unc_or_device_path(r"\\server\share\a.md"));
    }
}
