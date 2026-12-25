//! The line of a text. libxml2 reads a text in pieces (`xmlParseCharDataInternal`, parser.c:4392-4640), and the node gets
//! the line where the first piece ends (SAX2.c:1924-1934), not the line where the text ends.

use super::*;
use crate::parse::conversion::{CHUNK, READ};

/// The slow road hands over a piece when it has this many bytes (`XML_PARSER_BIG_BUFFER_SIZE`, parser.c:101).
const PIECE: usize = 300;

/// Where a character of the document stands in its file.
pub(super) struct FilePlace {
    /// The last character that was asked for.
    char: usize,
    /// Its place in the file.
    byte: usize,
}

impl FilePlace {
    /// `None` when the file was converted: its characters have another length there.
    pub(super) fn new(text: &str, file: &[u8]) -> Option<FilePlace> {
        file.ends_with(text.as_bytes()).then(|| FilePlace {
            char: 0,
            byte: file.len() - text.len(),
        })
    }

    /// The start of an external entity.
    pub(super) fn of_entity(text: &[char]) -> Option<FilePlace> {
        let head: String = text.iter().take(200).collect();
        let encoding = scan_declared_encoding(head.as_bytes());
        encoding
            .is_none_or(|name| name.eq_ignore_ascii_case("UTF-8"))
            .then_some(FilePlace { char: 0, byte: 0 })
    }
}

/// The characters of the fast road. A `]` belongs to it too, because `]]>` is an error.
fn is_fast(c: char) -> bool {
    matches!(c, '\t' | '\n' | ' '..='\x7f') && c != '<' && c != '&'
}

impl Parser {
    /// The end of the first piece of the text from `start` to `end`.
    pub(super) fn first_piece(&mut self, start: usize, end: usize) -> usize {
        let read = self.read_until(start, end).min(end);
        let fast = |from: usize| {
            let run = &self.input[from.min(read)..read];
            from + run.iter().take_while(|c| is_fast(**c)).count()
        };
        let mut from = start;
        let mut to = fast(from);
        if to == start && self.input[start..end].starts_with(&['\r', '\n']) {
            // The piece starts with the line feed.
            from += 1;
            let next = self.input.get(start + 2);
            if next.is_some_and(|c| *c == '<' || is_fast(*c)) {
                to = fast(start + 2);
            }
        }
        if to > start {
            return to;
        }
        let mut bytes = 0;
        while from < end && bytes < PIECE {
            if self.input[from..end].starts_with(&['\r', '\n']) {
                from += 1;
            }
            bytes += self.input[from].len_utf8();
            from += 1;
        }
        from
    }

    /// How far the file has been read when the parser stands at `at`: in pieces of 4000 bytes, the next one when fewer
    /// than 250 are left. Behind `end` it doesn't matter, and most texts end long before the piece does.
    fn read_until(&mut self, at: usize, end: usize) -> usize {
        if !self.expanded_text.is_empty() {
            return usize::MAX;
        }
        let Some(place) = &mut self.file_place else {
            return usize::MAX;
        };
        if at < place.char {
            return usize::MAX;
        }
        let bytes = |chars: &[char]| chars.iter().map(|c| c.len_utf8()).sum::<usize>();
        place.byte += bytes(&self.input[place.char..at]);
        place.char = at;
        let mut left = (place.byte + CHUNK).div_ceil(READ) * READ - place.byte;
        let mut until = at;
        for c in &self.input[at..end] {
            if c.len_utf8() > left {
                break;
            }
            left -= c.len_utf8();
            until += 1;
        }
        until
    }
}

#[cfg(test)]
mod tests {
    /// The line of the first text in the document.
    fn line(xml: &str) -> u32 {
        let doc = crate::parse::parse(xml.as_bytes()).unwrap();
        let root = doc.children(doc.root())[0];
        doc.get(doc.children(root)[0]).line
    }

    #[test]
    fn a_text_has_the_line_where_its_first_piece_ends() {
        assert_eq!(line("<r>a\nb\n</r>"), 3);
        assert_eq!(line("<r>aa\r\n  </r>"), 1);
        assert_eq!(line("<r>\r\n \r\n</r>"), 2);
        assert_eq!(line("<r>\n\u{e9}\n</r>"), 2);
        assert_eq!(line("<r>\u{e9}\n\n</r>"), 3);
    }

    #[test]
    fn a_long_text_ends_its_first_piece_where_the_file_was_read_to() {
        let text = "a line of text\n".repeat(400);
        assert!(line(&format!("<r>{text}</r>")) < 300);
        let wide = "\u{e9}\n".repeat(400);
        assert_eq!(line(&format!("<r>{wide}</r>")), 101);
    }
}
