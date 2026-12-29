//! Detection and decoding for non-UTF-8 text files.
//!
//! This module is the single algorithm implementation for legacy text
//! encodings. The file service owns reading bytes, BOM handling, newline
//! normalization and typed I/O errors; documents decoded here are always
//! display-only because their source bytes cannot be reconstructed safely.
//!
//! UTF-8 is handled before this module is entered, so the fast editable path
//! never pays for detection. Detection uses a bounded prefix sample and a
//! deterministic pure-Rust detector, independent of the OS code page.

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{
    BIG5, DecoderResult, EUC_JP, EUC_KR, Encoding, GBK, IBM866, ISO_8859_2, ISO_8859_4, ISO_8859_5,
    ISO_8859_6, ISO_8859_7, ISO_8859_8, ISO_8859_13, KOI8_U, SHIFT_JIS, UTF_8, UTF_16BE, UTF_16LE,
    WINDOWS_874, WINDOWS_1250, WINDOWS_1251, WINDOWS_1252, WINDOWS_1253, WINDOWS_1254,
    WINDOWS_1255, WINDOWS_1256, WINDOWS_1257, WINDOWS_1258,
};

/// Maximum malformed byte sequences accepted for a file at least
/// [`SHORT_FILE_BYTES`] long.
pub const MAX_DECODE_ERRORS: usize = 16;
/// Files shorter than this may still be valid text with one damaged byte.
pub const SHORT_FILE_BYTES: usize = 4 * 1024;
/// Maximum malformed sequences accepted for a short file.
pub const MAX_SHORT_DECODE_ERRORS: usize = 1;
/// Source bytes sampled by detection and binary screening.
pub const DETECTION_SAMPLE_BYTES: usize = 64 * 1024;

/// Text encoding of a document source file.
///
/// `Utf8` is the editable default. Every other variant is display-only and
/// makes the document intrinsically read-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceEncoding {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
    Gbk,
    Big5,
    ShiftJis,
    EucJp,
    EucKr,
    Ibm866,
    Windows874,
    Windows1250,
    Windows1251,
    Windows1252,
    Windows1253,
    Windows1254,
    Windows1255,
    Windows1256,
    Windows1257,
    Windows1258,
    Iso8859_2,
    Iso8859_4,
    Iso8859_5,
    Iso8859_6,
    Iso8859_7,
    Iso8859_8,
    Iso8859_13,
    Koi8U,
}

impl SourceEncoding {
    /// Canonical label shown in the status bar.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
            Self::Gbk => "GBK",
            Self::Big5 => "Big5",
            Self::ShiftJis => "Shift_JIS",
            Self::EucJp => "EUC-JP",
            Self::EucKr => "EUC-KR",
            Self::Ibm866 => "IBM866",
            Self::Windows874 => "windows-874",
            Self::Windows1250 => "windows-1250",
            Self::Windows1251 => "windows-1251",
            Self::Windows1252 => "windows-1252",
            Self::Windows1253 => "windows-1253",
            Self::Windows1254 => "windows-1254",
            Self::Windows1255 => "windows-1255",
            Self::Windows1256 => "windows-1256",
            Self::Windows1257 => "windows-1257",
            Self::Windows1258 => "windows-1258",
            Self::Iso8859_2 => "ISO-8859-2",
            Self::Iso8859_4 => "ISO-8859-4",
            Self::Iso8859_5 => "ISO-8859-5",
            Self::Iso8859_6 => "ISO-8859-6",
            Self::Iso8859_7 => "ISO-8859-7",
            Self::Iso8859_8 => "ISO-8859-8",
            Self::Iso8859_13 => "ISO-8859-13",
            Self::Koi8U => "KOI8-U",
        }
    }

    /// Whether this encoding makes a document display-only.
    pub const fn is_read_only(self) -> bool {
        !matches!(self, Self::Utf8)
    }

    /// Legacy encodings selectable for manual display-only decoding.
    ///
    /// UTF-8 stays on the editable strict path and is intentionally absent.
    pub const fn display_encodings() -> &'static [SourceEncoding] {
        &[
            Self::Utf16Le,
            Self::Utf16Be,
            Self::Gbk,
            Self::Big5,
            Self::ShiftJis,
            Self::EucJp,
            Self::EucKr,
            Self::Ibm866,
            Self::Windows874,
            Self::Windows1250,
            Self::Windows1251,
            Self::Windows1252,
            Self::Windows1253,
            Self::Windows1254,
            Self::Windows1255,
            Self::Windows1256,
            Self::Windows1257,
            Self::Windows1258,
            Self::Iso8859_2,
            Self::Iso8859_4,
            Self::Iso8859_5,
            Self::Iso8859_6,
            Self::Iso8859_7,
            Self::Iso8859_8,
            Self::Iso8859_13,
            Self::Koi8U,
        ]
    }

    fn from_encoding(encoding: &'static Encoding) -> Option<Self> {
        let matched = if encoding == UTF_16LE {
            Self::Utf16Le
        } else if encoding == UTF_16BE {
            Self::Utf16Be
        } else if encoding == GBK {
            Self::Gbk
        } else if encoding == BIG5 {
            Self::Big5
        } else if encoding == SHIFT_JIS {
            Self::ShiftJis
        } else if encoding == EUC_JP {
            Self::EucJp
        } else if encoding == EUC_KR {
            Self::EucKr
        } else if encoding == IBM866 {
            Self::Ibm866
        } else if encoding == WINDOWS_874 {
            Self::Windows874
        } else if encoding == WINDOWS_1250 {
            Self::Windows1250
        } else if encoding == WINDOWS_1251 {
            Self::Windows1251
        } else if encoding == WINDOWS_1252 {
            Self::Windows1252
        } else if encoding == WINDOWS_1253 {
            Self::Windows1253
        } else if encoding == WINDOWS_1254 {
            Self::Windows1254
        } else if encoding == WINDOWS_1255 {
            Self::Windows1255
        } else if encoding == WINDOWS_1256 {
            Self::Windows1256
        } else if encoding == WINDOWS_1257 {
            Self::Windows1257
        } else if encoding == WINDOWS_1258 {
            Self::Windows1258
        } else if encoding == ISO_8859_2 {
            Self::Iso8859_2
        } else if encoding == ISO_8859_4 {
            Self::Iso8859_4
        } else if encoding == ISO_8859_5 {
            Self::Iso8859_5
        } else if encoding == ISO_8859_6 {
            Self::Iso8859_6
        } else if encoding == ISO_8859_7 {
            Self::Iso8859_7
        } else if encoding == ISO_8859_8 {
            Self::Iso8859_8
        } else if encoding == ISO_8859_13 {
            Self::Iso8859_13
        } else if encoding == KOI8_U {
            Self::Koi8U
        } else {
            return None;
        };
        Some(matched)
    }

    fn as_encoding(self) -> &'static Encoding {
        match self {
            Self::Utf8 => UTF_8,
            Self::Utf16Le => UTF_16LE,
            Self::Utf16Be => UTF_16BE,
            Self::Gbk => GBK,
            Self::Big5 => BIG5,
            Self::ShiftJis => SHIFT_JIS,
            Self::EucJp => EUC_JP,
            Self::EucKr => EUC_KR,
            Self::Ibm866 => IBM866,
            Self::Windows874 => WINDOWS_874,
            Self::Windows1250 => WINDOWS_1250,
            Self::Windows1251 => WINDOWS_1251,
            Self::Windows1252 => WINDOWS_1252,
            Self::Windows1253 => WINDOWS_1253,
            Self::Windows1254 => WINDOWS_1254,
            Self::Windows1255 => WINDOWS_1255,
            Self::Windows1256 => WINDOWS_1256,
            Self::Windows1257 => WINDOWS_1257,
            Self::Windows1258 => WINDOWS_1258,
            Self::Iso8859_2 => ISO_8859_2,
            Self::Iso8859_4 => ISO_8859_4,
            Self::Iso8859_5 => ISO_8859_5,
            Self::Iso8859_6 => ISO_8859_6,
            Self::Iso8859_7 => ISO_8859_7,
            Self::Iso8859_8 => ISO_8859_8,
            Self::Iso8859_13 => ISO_8859_13,
            Self::Koi8U => KOI8_U,
        }
    }
}

/// Decoded display text and its source-encoding metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedText {
    pub text: String,
    pub encoding: SourceEncoding,
    /// Number of malformed byte sequences replaced with U+FFFD.
    pub invalid_sequences: usize,
}

/// Why a non-UTF-8 file cannot be displayed as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// Binary data or a text file with too many malformed sequences.
    Binary,
    /// The detector selected an encoding outside the supported whitelist.
    UnsupportedEncoding { encoding: &'static str },
    /// A supported encoding had more malformed sequences than the limit.
    TooManyErrors {
        encoding: SourceEncoding,
        invalid_sequences: usize,
    },
}

/// Decode `bytes` with an explicitly selected legacy encoding for display.
///
/// Manual selection is an explicit user choice: malformed sequences are
/// replaced with U+FFFD and reported through `invalid_sequences`, but there is
/// no binary screen or error threshold that would block the display. The
/// automatic detection path continues to use [`decode_for_display`] and its
/// strict reliability checks.
pub fn decode_for_manual_display(bytes: &[u8], encoding: SourceEncoding) -> DecodedText {
    let (text, invalid_sequences, _) = decode_counting(bytes, encoding);
    DecodedText {
        text,
        encoding,
        invalid_sequences,
    }
}

/// Detect a supported legacy encoding and decode `bytes` for read-only display.
///
/// Callers must only pass bytes that failed strict UTF-8 validation and carry
/// no recognized BOM (BOM handling belongs to the file service).
pub fn detect_and_decode(bytes: &[u8]) -> Result<DecodedText, DecodeError> {
    if bytes.is_empty() {
        return Ok(DecodedText {
            text: String::new(),
            encoding: SourceEncoding::Utf8,
            invalid_sequences: 0,
        });
    }
    if let Some(encoding) = detect_bomless_utf16(bytes) {
        return decode_for_display(bytes, encoding);
    }
    if looks_binary(bytes) {
        return Err(DecodeError::Binary);
    }
    let encoding = detect_legacy_encoding(bytes);
    let Some(source_encoding) = SourceEncoding::from_encoding(encoding) else {
        return Err(DecodeError::UnsupportedEncoding {
            encoding: encoding.name(),
        });
    };
    decode_for_display(bytes, source_encoding)
}

/// Decode bytes with a known encoding for read-only display.
///
/// The file service strips recognized BOMs and chooses UTF-16LE/BE before
/// calling this function. UTF-8 is kept in the editable fast path and is not
/// expected here, though decoding it is well-defined.
pub fn decode_for_display(
    bytes: &[u8],
    encoding: SourceEncoding,
) -> Result<DecodedText, DecodeError> {
    let (text, invalid_sequences, invalid_bytes) = decode_counting(bytes, encoding);
    if decoded_looks_binary(&text) {
        return Err(DecodeError::Binary);
    }
    if !within_error_limit(bytes.len(), invalid_sequences, invalid_bytes) {
        return Err(DecodeError::TooManyErrors {
            encoding,
            invalid_sequences,
        });
    }
    Ok(DecodedText {
        text,
        encoding,
        invalid_sequences,
    })
}

fn detect_legacy_encoding(bytes: &[u8]) -> &'static Encoding {
    let sample = &bytes[..bytes.len().min(DETECTION_SAMPLE_BYTES)];
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
    detector.feed(sample, true);
    detector.guess(None, Utf8Detection::Deny)
}

/// Detect unmarked UTF-16 using the alternating-NUL pattern of ASCII text.
///
/// CJK-only UTF-16 without a BOM has no reliable NUL pattern; it is left to
/// legacy detection/unsupported rejection instead of guessing silently.
pub fn detect_bomless_utf16(bytes: &[u8]) -> Option<SourceEncoding> {
    let sample = &bytes[..bytes.len().min(DETECTION_SAMPLE_BYTES)];
    if sample.len() < 4 || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let mut zero_even = 0usize;
    let mut zero_odd = 0usize;
    for (index, byte) in sample.iter().enumerate() {
        if *byte == 0 {
            if index % 2 == 0 {
                zero_even += 1;
            } else {
                zero_odd += 1;
            }
        }
    }
    let leading = zero_odd.max(zero_even);
    let trailing = zero_odd.min(zero_even);
    // At least 12.5% of sampled bytes are NUL and one parity strongly leads.
    if leading * 8 < sample.len() || leading < trailing.saturating_mul(4).saturating_add(4) {
        return None;
    }
    if zero_odd > zero_even {
        Some(SourceEncoding::Utf16Le)
    } else {
        Some(SourceEncoding::Utf16Be)
    }
}

/// Whether the bounded byte prefix looks binary (NUL or too many controls).
///
/// Shared by document opening and folder search so both skip the same files.
pub fn looks_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(DETECTION_SAMPLE_BYTES)];
    let mut controls = 0usize;
    for &byte in sample {
        if byte == 0 {
            return true;
        }
        if (byte < 0x20 && !matches!(byte, b'\t' | b'\n' | b'\r' | 0x0C)) || byte == 0x7F {
            controls += 1;
        }
    }
    controls * 10 > sample.len()
}

fn decoded_looks_binary(text: &str) -> bool {
    let mut total = 0usize;
    let mut controls = 0usize;
    for character in text.chars().take(DETECTION_SAMPLE_BYTES / 2) {
        total += 1;
        let code = character as u32;
        if (code < 0x20 && !matches!(character, '\t' | '\n' | '\r' | '\u{0C}')) || code == 0x7F {
            controls += 1;
        }
    }
    total > 0 && controls * 10 > total
}

fn within_error_limit(byte_len: usize, errors: usize, invalid_bytes: usize) -> bool {
    if errors == 0 {
        return true;
    }
    if byte_len < SHORT_FILE_BYTES {
        errors <= MAX_SHORT_DECODE_ERRORS
    } else {
        errors <= MAX_DECODE_ERRORS && invalid_bytes <= byte_len / 1000
    }
}

/// Decode while counting malformed sequences and their source bytes.
///
/// `encoding_rs` exposes a boolean error flag on its convenience methods; the
/// streaming decoder loop below preserves one error event per malformed byte
/// sequence so the limit does not depend on scanning output U+FFFD characters
/// (which can occur literally in valid source text).
fn decode_counting(bytes: &[u8], encoding: SourceEncoding) -> (String, usize, usize) {
    let mut decoder = encoding.as_encoding().new_decoder_without_bom_handling();
    let mut text = String::with_capacity(bytes.len().min(1024 * 1024));
    let mut rest = bytes;
    let mut invalid_sequences = 0usize;
    let mut invalid_bytes = 0usize;

    loop {
        if rest.is_empty() {
            break;
        }
        let capacity = decoder
            .max_utf8_buffer_length(rest.len())
            .unwrap_or_else(|| rest.len().saturating_mul(3).saturating_add(16))
            .max(4);
        text.reserve(capacity);
        let (result, read) = decoder.decode_to_string_without_replacement(rest, &mut text, true);
        rest = &rest[read..];
        match result {
            DecoderResult::InputEmpty => break,
            DecoderResult::OutputFull => {
                if read == 0 {
                    // `max_utf8_buffer_length` already covers the worst case;
                    // this guard only prevents an infinite loop on an
                    // unexpected decoder state.
                    break;
                }
            }
            DecoderResult::Malformed(length, _after) => {
                invalid_sequences += 1;
                invalid_bytes = invalid_bytes.saturating_add(usize::from(length).max(1));
                text.push('\u{FFFD}');
                if read == 0 && !rest.is_empty() {
                    // The decoder always consumes malformed input, but keep
                    // progress guaranteed if a dependency changes behaviour.
                    rest = &rest[1..];
                }
            }
        }
    }

    (text, invalid_sequences, invalid_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gbk_bytes() -> Vec<u8> {
        // "标题 Title\n第二行\n" encoded as GBK.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&[0xB1, 0xEA, 0xCC, 0xE2]);
        bytes.extend_from_slice(b" Title\n");
        bytes.extend_from_slice(&[0xB5, 0xDA, 0xB6, 0xFE, 0xD0, 0xD0]);
        bytes.extend_from_slice(b"\n");
        bytes
    }

    #[test]
    fn labels_are_stable_and_only_utf8_is_editable() {
        assert_eq!(SourceEncoding::Utf8.label(), "UTF-8");
        assert_eq!(SourceEncoding::Gbk.label(), "GBK");
        assert_eq!(SourceEncoding::ShiftJis.label(), "Shift_JIS");
        assert!(!SourceEncoding::Utf8.is_read_only());
        for encoding in [
            SourceEncoding::Utf16Le,
            SourceEncoding::Utf16Be,
            SourceEncoding::Gbk,
            SourceEncoding::Big5,
            SourceEncoding::Windows1252,
        ] {
            assert!(encoding.is_read_only());
        }
    }

    #[test]
    fn manual_display_encodings_cover_every_legacy_variant_once() {
        let encodings = SourceEncoding::display_encodings();
        assert_eq!(encodings.len(), 26);
        assert!(encodings.iter().all(|encoding| encoding.is_read_only()));
        assert!(!encodings.contains(&SourceEncoding::Utf8));
        for (index, encoding) in encodings.iter().enumerate() {
            assert_eq!(
                encodings.iter().position(|other| other == encoding),
                Some(index),
                "duplicate display encoding {encoding:?}"
            );
            assert!(!encoding.label().is_empty());
        }
    }

    #[test]
    fn manual_display_decode_is_lossy_and_skips_binary_screen() {
        let malformed = [0xFF, 0xFE, 0xFF, 0xFE];
        let err = decode_for_display(&malformed, SourceEncoding::Gbk).unwrap_err();
        assert!(matches!(err, DecodeError::TooManyErrors { .. }));
        let manual = decode_for_manual_display(&malformed, SourceEncoding::Gbk);
        assert!(manual.invalid_sequences > 1);
        assert!(manual.text.contains('\u{FFFD}'));

        let controls = [0x00, 0x01, 0x02];
        assert_eq!(
            decode_for_display(&controls, SourceEncoding::Windows1252).unwrap_err(),
            DecodeError::Binary
        );
        let manual = decode_for_manual_display(&controls, SourceEncoding::Windows1252);
        assert_eq!(manual.invalid_sequences, 0);
        assert_eq!(manual.text.chars().collect::<Vec<_>>().len(), 3);
        assert!(manual.text.chars().any(char::is_control));
    }

    #[test]
    fn detects_and_decodes_gbk_text() {
        let decoded = detect_and_decode(&gbk_bytes()).expect("GBK should decode");
        assert_eq!(decoded.encoding, SourceEncoding::Gbk);
        assert_eq!(decoded.text, "标题 Title\n第二行\n");
        assert_eq!(decoded.invalid_sequences, 0);
    }

    #[test]
    fn decodes_common_multibyte_and_single_byte_encodings() {
        let cases: &[([u8; 6], SourceEncoding, &str)] = &[
            ([0xA4, 0xA4, 0xA4, 0xE5, 0, 0], SourceEncoding::Big5, "中文"),
            (
                [0x93, 0xFA, 0x96, 0x7B, 0x8C, 0xEA],
                SourceEncoding::ShiftJis,
                "日本語",
            ),
            (
                [0xC6, 0xFC, 0xCB, 0xDC, 0xB8, 0xEC],
                SourceEncoding::EucJp,
                "日本語",
            ),
            (
                [0xC7, 0xD1, 0xB1, 0xDB, 0, 0],
                SourceEncoding::EucKr,
                "한글",
            ),
            (
                [0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2],
                SourceEncoding::Windows1251,
                "Привет",
            ),
        ];
        for (bytes, encoding, expected) in cases {
            let length = if matches!(encoding, SourceEncoding::Big5 | SourceEncoding::EucKr) {
                4
            } else {
                6
            };
            let decoded = decode_for_display(&bytes[..length], *encoding).unwrap();
            assert_eq!(&decoded.text, expected, "{encoding:?}");
            assert_eq!(decoded.invalid_sequences, 0, "{encoding:?}");
        }
    }

    #[test]
    fn gbk_decoder_accepts_gb18030_four_byte_sequences() {
        let decoded = decode_for_display(&[0x94, 0x39, 0xFC, 0x36], SourceEncoding::Gbk).unwrap();
        assert_eq!(decoded.text, "😀");
        assert_eq!(decoded.invalid_sequences, 0);
    }

    #[test]
    fn detects_windows_1252_legacy_text() {
        let bytes = b"caf\xE9 na\xEFve\n";
        let decoded = detect_and_decode(bytes).expect("Windows-1252 should decode");
        assert_eq!(decoded.encoding, SourceEncoding::Windows1252);
        assert_eq!(decoded.text, "café naïve\n");
        assert_eq!(decoded.invalid_sequences, 0);
    }

    #[test]
    fn detects_bomless_utf16_with_nul_pattern() {
        let text = "hello\n";
        let mut le = Vec::new();
        let mut be = Vec::new();
        for unit in text.encode_utf16() {
            le.extend_from_slice(&unit.to_le_bytes());
            be.extend_from_slice(&unit.to_be_bytes());
        }
        let le_decoded = detect_and_decode(&le).expect("UTF-16LE");
        assert_eq!(le_decoded.encoding, SourceEncoding::Utf16Le);
        assert_eq!(le_decoded.text, text);
        let be_decoded = detect_and_decode(&be).expect("UTF-16BE");
        assert_eq!(be_decoded.encoding, SourceEncoding::Utf16Be);
        assert_eq!(be_decoded.text, text);
    }

    #[test]
    fn short_file_allows_one_replaced_sequence() {
        let decoded = decode_for_display(b"good \x81 text", SourceEncoding::Gbk)
            .expect("one replacement is within limit");
        assert!(decoded.text.contains('\u{FFFD}'));
        assert_eq!(decoded.invalid_sequences, 1);
    }

    #[test]
    fn short_file_rejects_two_replaced_sequences() {
        let err = decode_for_display(b"\x81 \x81 x", SourceEncoding::Gbk).unwrap_err();
        assert!(matches!(
            err,
            DecodeError::TooManyErrors {
                invalid_sequences: 2,
                ..
            }
        ));
    }

    #[test]
    fn literal_replacement_character_is_not_counted_as_an_error() {
        let bytes = "valid \u{FFFD} text".as_bytes();
        let decoded = decode_for_display(bytes, SourceEncoding::Utf8).expect("valid text");
        assert_eq!(decoded.invalid_sequences, 0);
        assert!(decoded.text.contains('\u{FFFD}'));
    }

    #[test]
    fn rejects_binary_with_nul_and_controls() {
        let bytes = [0x89, b'P', b'N', b'G', 0, 0, 0x1A, 0x0A, 0, 0];
        assert_eq!(detect_and_decode(&bytes).unwrap_err(), DecodeError::Binary);
        let controls = [1u8, 2, 3, 4, 5, 6, 7, 8, b'a', b'b'];
        assert_eq!(
            detect_and_decode(&controls).unwrap_err(),
            DecodeError::Binary
        );
    }

    #[test]
    fn explicit_utf16_decode_replaces_truncated_tail() {
        let bytes = [b'a', 0, b'b', 0, 0x41];
        let decoded = decode_for_display(&bytes, SourceEncoding::Utf16Le).unwrap();
        assert_eq!(decoded.text, "ab\u{FFFD}");
        assert_eq!(decoded.invalid_sequences, 1);
    }

    #[test]
    fn long_file_rejects_error_ratio_above_point_one_percent() {
        let mut within = vec![b'a'; 10_000];
        for index in 0..5 {
            within[index * 100] = 0x81;
            within[index * 100 + 1] = b' ';
        }
        let decoded = decode_for_display(&within, SourceEncoding::Gbk).expect("within 0.1%");
        assert_eq!(decoded.invalid_sequences, 5);

        let mut over_ratio = vec![b'a'; 10_000];
        for index in 0..16 {
            over_ratio[index * 100] = 0x81;
            over_ratio[index * 100 + 1] = b' ';
        }
        // 16 malformed sequences exceed the 0.1% source-byte allowance
        // (10 bytes for a 10,000-byte file).
        let err = decode_for_display(&over_ratio, SourceEncoding::Gbk).unwrap_err();
        assert!(matches!(err, DecodeError::TooManyErrors { .. }));

        let mut too_many = vec![b'a'; 10_000];
        for index in 0..17 {
            too_many[index * 10] = 0x81;
            too_many[index * 10 + 1] = b' ';
        }
        let err = decode_for_display(&too_many, SourceEncoding::Gbk).unwrap_err();
        assert!(matches!(
            err,
            DecodeError::TooManyErrors {
                invalid_sequences: 17,
                ..
            }
        ));
    }
}
