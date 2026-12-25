//! What is too long without `--huge`: names, and text that the parser has to keep together.

use super::*;
use crate::parse::TEXT_MAX;
use crate::parse::conversion::{CHUNK, READ};
use crate::tree::NodeId;

/// `XML_MAX_NAME_LENGTH` (parserInternals.h:60).
const NAME_MAX: usize = 50_000;

/// A document starts with its first piece in the buffer. Behind it, libxml2 has dropped what was before a tag.
const FIRST_PIECE: usize = READ - 2 * CHUNK;

impl Parser {
    /// Where the parser gives up in a value, comment or instruction that starts at `start`, unless it ends before.
    ///
    /// libxml2 keeps all of it in the buffer, and looks how much that is whenever it reads more of the file
    /// (`xmlParserGrow`, parserInternals.c:331-337): after every 4000 bytes, and at each of the last characters. The
    /// text of an entity is in memory already.
    pub(super) fn too_much_at(&self, start: usize) -> usize {
        let len = self.input.len();
        if self.opts.huge
            || len * 4 <= TEXT_MAX
            || self.in_entity_content()
            || !self.pe_stack.is_empty()
        {
            return usize::MAX;
        }
        let bytes = |chars: &[char]| chars.iter().map(|c| c.len_utf8()).sum::<usize>();
        let mut at = bytes(&self.input[..start]);
        let total = at + bytes(&self.input[start..]);
        let first = if at < FIRST_PIECE { 0 } else { at };
        let read_to = |at: usize| (at + CHUNK).div_ceil(READ);
        for (i, c) in self.input[start..].iter().enumerate() {
            let more = read_to(at) != read_to(at.saturating_sub(1)) || total - at < CHUNK;
            if at - first > TEXT_MAX && more {
                return start + i;
            }
            at += c.len_utf8();
        }
        usize::MAX
    }

    /// The error at the place that [`Parser::too_much_at`] has found.
    pub(super) fn too_much(&mut self) -> Error {
        self.fail("INTERNAL_ERROR", "Huge input lookup".to_string())
    }

    /// Whether a text of `len` bytes would make the text node at the end of `parent` too long (SAX2.c:2610-2614).
    pub(super) fn text_over_cap(&self, parent: NodeId, len: usize) -> bool {
        self.counted_text(parent) + len > self.accum_limit()
    }

    /// The bytes that count in the text node at the end of `parent`.
    fn counted_text(&self, parent: NodeId) -> usize {
        let Some((text, len)) = self.last_text(parent) else {
            return 0;
        };
        match self.uncounted {
            Some((node, before)) if node == text => len.saturating_sub(before),
            _ => len,
        }
    }

    fn last_text(&self, parent: NodeId) -> Option<(NodeId, usize)> {
        let id = *self.doc.children(parent).last()?;
        let node = self.doc.get(id);
        let value = node
            .value
            .as_ref()
            .filter(|_| node.kind == crate::tree::NodeKind::Text)?;
        Some((id, value.len()))
    }

    /// Don't count the text so far at the start and at the end of an entity. libxml2 reads its text into a tree of its
    /// own, and joins the texts without a look at their length (parser.c:7396-7400).
    pub(super) fn count_text_from_here(&mut self) {
        self.uncounted = self.last_text(self.current_parent());
    }

    /// The error about a text from `start` to the cursor that makes a text node too long.
    pub(super) fn huge_run(&mut self, parent: NodeId, start: usize) -> Error {
        let end = self.pos;
        let bytes = |chars: &[char]| chars.iter().map(|c| c.len_utf8()).sum::<usize>();
        let from = bytes(&self.input[..start]);
        let last = from + self.accum_limit().saturating_sub(self.counted_text(parent));
        // The text is handed over in the pieces in which the file is read. The cursor stays in front of a piece.
        let piece = last / READ * READ;
        let mut at = from;
        let mut found = [start, end];
        for (i, c) in self.input[start..end].iter().enumerate() {
            if at <= piece {
                found[0] = start + i;
            }
            if at >= piece + READ {
                found[1] = start + i;
                break;
            }
            at += c.len_utf8();
        }
        if self.in_entity_content() {
            found = [end, end];
        }
        self.pos = found[0];
        let error = self.huge_text();
        for diag in self.diag.iter_mut().rev().take(2) {
            if diag.pos == found[0] {
                diag.at = found[1];
            }
        }
        error
    }

    /// The error about a text node that would get too long.
    pub(super) fn huge_text(&mut self) -> Error {
        self.stop_early("NO_MEMORY", "xmlSAX2Characters: huge text node")
    }

    /// An error after which libxml2 only stops at the next look at its state. It complains about the rest of the
    /// document first (parser.c:10957).
    pub(super) fn stop_early(&mut self, code: &'static str, msg: &str) -> Error {
        if self.in_entity_content() || self.pos >= self.input.len() {
            return self.fail(code, msg.to_string());
        }
        self.record(code, msg.to_string(), false);
        let msg = "Extra content at the end of the document".to_string();
        self.fail("DOCUMENT_END", msg)
    }

    /// Whether a name of this length is refused.
    pub(super) fn is_long_name(&self, bytes: usize) -> bool {
        bytes > if self.opts.huge { TEXT_MAX } else { NAME_MAX }
    }

    /// The name that was read, or `None` after an error about its length (`kind` is what the message says). The cursor
    /// stays behind it: a name this long is never in the buffer as a whole, where libxml2 would stay in front of it.
    pub(super) fn short_name(
        &mut self,
        name: Option<String>,
        kind: &str,
    ) -> Result<Option<String>, Error> {
        if !name
            .as_ref()
            .is_some_and(|name| self.is_long_name(name.len()))
        {
            return Ok(name);
        }
        self.long_name(kind)?;
        Ok(None)
    }

    /// The error about a name that is too long.
    pub(super) fn long_name(&mut self, kind: &str) -> Result<(), Error> {
        let msg = format!("Name too long: {kind}");
        self.carry_on_named("NAME_TOO_LONG", msg, Some(kind), 0)
    }
}

#[cfg(test)]
mod tests {
    use crate::parse::{ParseOptions, XSLT_PARSE_OPTIONS, parse, parse_at};

    fn messages(xml: &str) -> Vec<String> {
        match parse(xml.as_bytes()) {
            Ok(_) => Vec::new(),
            Err(crate::Error::XmlBlock(_, rows)) => rows
                .iter()
                .filter_map(|row| row.split_once(" error : "))
                .map(|(_, msg)| msg.chars().take(40).collect())
                .collect(),
            Err(other) => vec![format!("{other:?}")],
        }
    }

    #[test]
    fn a_name_may_have_50000_bytes() {
        let long = |n: usize| "x".repeat(n);
        assert!(messages(&format!("<{}/>", long(50_000))).is_empty());
        let xml = format!("<{}/>", long(50_001));
        assert_eq!(
            messages(&xml)[..2],
            ["Name too long: NCName", "StartTag: invalid element name"]
        );
        let huge = ParseOptions {
            huge: true,
            ..XSLT_PARSE_OPTIONS
        };
        assert!(parse_at(xml.as_bytes(), None, huge).is_ok());
        let wide = format!("<r>&{};</r>", "\u{e9}".repeat(25_001));
        assert_eq!(
            messages(&wide)[..2],
            ["Name too long: Name", "xmlParseEntityRef: no name"]
        );
        let token = format!(
            "<!DOCTYPE r [<!ATTLIST r a ({}) #IMPLIED>]><r/>",
            long(50_001)
        );
        assert_eq!(messages(&token)[0], "Name too long: NmToken");
    }

    #[test]
    fn a_text_joins_an_entity_without_a_limit() {
        let xml = format!(
            "<!DOCTYPE r [<!ENTITY e 'yyy'>]><r>{}&e;yyy</r>",
            "x".repeat(10_000_000)
        );
        assert!(messages(&xml).is_empty());
        let xml = xml.replace("</r>", "<!--c--></r>").replace("&e;", "");
        assert_eq!(
            messages(&xml),
            [
                "xmlSAX2Characters: huge text node",
                "Extra content at the end of the document"
            ]
        );
    }

    #[test]
    fn what_stays_in_the_buffer_has_a_limit() {
        for (before, after) in [
            ("<r a='", "'/>"),
            ("<r><?p ", "?></r>"),
            ("<r><![CDATA[", "]]></r>"),
        ] {
            let xml = |n: usize| {
                format!(
                    "{before}{}{after}",
                    "x".repeat(n - before.len() - after.len())
                )
            };
            assert!(messages(&xml(10_000_000)).is_empty());
            assert_eq!(messages(&xml(10_000_010)), ["Huge input lookup"]);
        }
    }
}
