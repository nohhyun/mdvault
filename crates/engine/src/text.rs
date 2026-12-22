//! Converting between bytes on disk and text in the editor without losing anything.

use crate::{NoteText, TextFormat};
use mdvault_storage::FileContent;

const BOM: &str = "\u{feff}";

pub fn decode(content: FileContent) -> NoteText {
    let hash = content.hash.to_hex();
    let (text, editable) = match String::from_utf8(content.bytes) {
        Ok(text) => (text, true),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), false),
    };
    let (bom, text) = match text.strip_prefix(BOM) {
        Some(rest) => (true, rest.to_owned()),
        None => (false, text),
    };
    let crlf = only_crlf(&text);
    let text = if crlf {
        text.replace("\r\n", "\n")
    } else {
        text
    };
    NoteText {
        text,
        hash,
        format: TextFormat { bom, crlf },
        editable,
    }
}

pub fn encode(text: &str, format: TextFormat) -> Vec<u8> {
    let mut out = String::with_capacity(text.len() + 3);
    if format.bom {
        out.push_str(BOM);
    }
    if format.crlf {
        out.push_str(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
    } else {
        out.push_str(text);
    }
    out.into_bytes()
}

/// True if there are line breaks and all of them are CRLF. Mixed files are edited as they are.
fn only_crlf(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut found = false;
    for (i, b) in bytes.iter().enumerate() {
        match b {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => found = true,
            b'\r' => return false,
            b'\n' if i == 0 || bytes[i - 1] != b'\r' => return false,
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdvault_storage::ContentHash;

    fn content(bytes: &[u8]) -> FileContent {
        FileContent {
            bytes: bytes.to_vec(),
            hash: ContentHash::of(bytes),
        }
    }

    #[test]
    fn unedited_text_keeps_its_bytes() {
        for text in [
            "",
            "a",
            "a\nb\n",
            "a\r\nb\r\n",
            "a\r\nb\nc\r",
            "\u{feff}a\r\nb",
            "\r",
            "\n",
            "\u{feff}",
            "a\r\r\n",
            "여행\r\n",
        ] {
            let note = decode(content(text.as_bytes()));
            assert!(note.editable);
            assert_eq!(encode(&note.text, note.format), text.as_bytes(), "{text:?}");
        }
    }

    #[test]
    fn edits_use_the_files_line_endings() {
        let note = decode(content(b"a\r\nb\r\n"));
        assert_eq!(note.text, "a\nb\n");
        assert_eq!(encode("a\nnew\nb\n", note.format), b"a\r\nnew\r\nb\r\n");
    }

    #[test]
    fn other_encodings_are_not_editable() {
        assert!(!decode(content(b"caf\xe9")).editable);
    }
}
