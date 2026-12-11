// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Text encoding of playlist files.
//!
//! Reading: a byte order mark decides (UTF-8 or UTF-16); otherwise valid
//! UTF-8 is UTF-8 and anything else is Windows-1252, the superset of
//! Latin-1 that older Windows tools wrote. Writing: UTF-8 without BOM, or
//! Windows-1252 for `.m3u` files when the user wants the original encoding
//! kept.

use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};

/// The encoding a playlist file was read in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceEncoding {
    #[default]
    Utf8,
    /// UTF-8 with a byte order mark (which is never written back).
    Utf8WithBom,
    /// UTF-16 (little or big endian) with a byte order mark.
    Utf16,
    Windows1252,
}

/// Encodings Plaister writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8,
    Windows1252,
}

/// Decoded file contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub text: String,
    pub encoding: SourceEncoding,
}

/// Decodes playlist bytes; see the module documentation for the rules.
pub fn decode(bytes: &[u8]) -> Decoded {
    if let Some((encoding, bom_length)) = Encoding::for_bom(bytes) {
        let body = &bytes[bom_length..];
        if encoding == UTF_8 {
            if let Ok(text) = std::str::from_utf8(body) {
                return Decoded {
                    text: text.to_owned(),
                    encoding: SourceEncoding::Utf8WithBom,
                };
            }
            // A BOM followed by invalid UTF-8: fall through to Windows-1252.
            return decode_windows_1252(body);
        }
        let (text, _had_errors) = encoding.decode_without_bom_handling(body);
        return Decoded {
            text: text.into_owned(),
            encoding: SourceEncoding::Utf16,
        };
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Decoded {
            text: text.to_owned(),
            encoding: SourceEncoding::Utf8,
        },
        Err(_) => decode_windows_1252(bytes),
    }
}

fn decode_windows_1252(bytes: &[u8]) -> Decoded {
    let (text, _had_errors) = WINDOWS_1252.decode_without_bom_handling(bytes);
    Decoded {
        text: text.into_owned(),
        encoding: SourceEncoding::Windows1252,
    }
}

/// Encodes text. Returns `None` if the text contains characters that the
/// encoding cannot represent (UTF-8 can represent everything).
pub fn encode(text: &str, encoding: TextEncoding) -> Option<Vec<u8>> {
    match encoding {
        TextEncoding::Utf8 => Some(text.as_bytes().to_vec()),
        TextEncoding::Windows1252 => {
            let (bytes, _, had_unmappable) = WINDOWS_1252.encode(text);
            (!had_unmappable).then(|| bytes.into_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_without_bom() {
        let decoded = decode("#EXTM3U\nBlå bær.mp3\n".as_bytes());
        assert_eq!(decoded.encoding, SourceEncoding::Utf8);
        assert_eq!(decoded.text, "#EXTM3U\nBlå bær.mp3\n");
    }

    #[test]
    fn utf8_bom_is_stripped() {
        let decoded = decode(b"\xEF\xBB\xBF#EXTM3U\n");
        assert_eq!(decoded.encoding, SourceEncoding::Utf8WithBom);
        assert_eq!(decoded.text, "#EXTM3U\n");
    }

    #[test]
    fn invalid_utf8_is_read_as_windows_1252() {
        // "Blå bær – ø" in Windows-1252: å=E5, æ=E6, en dash=96, ø=F8.
        let decoded = decode(b"Bl\xE5 b\xE6r \x96 \xF8.mp3");
        assert_eq!(decoded.encoding, SourceEncoding::Windows1252);
        assert_eq!(decoded.text, "Blå bær – ø.mp3");
    }

    #[test]
    fn utf16_with_bom() {
        let mut bytes = vec![0xFF, 0xFE];
        for unit in "æøå.mp3".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let decoded = decode(&bytes);
        assert_eq!(decoded.encoding, SourceEncoding::Utf16);
        assert_eq!(decoded.text, "æøå.mp3");
    }

    #[test]
    fn windows_1252_encoding_reports_unmappable_text() {
        assert_eq!(
            encode("æøå –", TextEncoding::Windows1252),
            Some(b"\xE6\xF8\xE5 \x96".to_vec())
        );
        assert_eq!(encode("日本", TextEncoding::Windows1252), None);
        assert_eq!(
            encode("日本", TextEncoding::Utf8),
            Some("日本".as_bytes().to_vec())
        );
    }
}
