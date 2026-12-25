//! What libxml2 reports about text that is not well-formed, and where it reads on (parser.c).
//!
//! The parser proper stops looking closely once something is wrong: it goes back to the start
//! of the piece and the functions here walk it the way libxml2 does, error by error. Nothing
//! they read reaches the tree, because a document with a fatal error is thrown away.

use super::*;

/// libxml2 reports this many errors, and this many warnings, of one document (error.c:21).
const MAX_REPORTS: usize = 100;

impl ParseDiag {
    /// libxml2's `xmlErrorLevel`: 1 a warning, 2 an error, 3 a fatal one.
    fn level(&self) -> i32 {
        match self.head.as_ref() {
            head if head.ends_with("warning") => 1,
            // SAX2.c:62-67: running out of room for a text is not a fatal error.
            _ if !self.fatal || self.code == "NO_MEMORY" => 2,
            _ => 3,
        }
    }
}

/// libxml2's number (`xmlParserErrors`, xmlerror.h) of a recorded failure.
fn error_number(code: &str) -> i32 {
    match code.split([':', ' ']).next().unwrap_or(code) {
        "NO_MEMORY" => 2,
        "DOCUMENT_EMPTY" => 4,
        "DOCUMENT_END" => 5,
        "INVALID_HEX_CHARREF" => 6,
        "INVALID_DEC_CHARREF" => 7,
        "INVALID_CHAR" => 9,
        "PEREF_IN_INT_SUBSET" => 21,
        "ENTITYREF_SEMICOL_MISSING" => 23,
        "PEREF_NO_NAME" => 24,
        "PEREF_SEMICOL_MISSING" => 25,
        "ENTITY_NOT_STARTED" => 36,
        "ENTITY_NOT_FINISHED" => 37,
        "LITERAL_NOT_STARTED" => 43,
        "LITERAL_NOT_FINISHED" => 44,
        "NOTATION_NOT_STARTED" => 48,
        "NOTATION_NOT_FINISHED" => 49,
        "ATTLIST_NOT_STARTED" => 50,
        "ATTLIST_NOT_FINISHED" => 51,
        "MIXED_NOT_STARTED" => 52,
        "ELEMCONTENT_NOT_STARTED" => 54,
        "ELEMCONTENT_NOT_FINISHED" => 55,
        "XMLDECL_NOT_STARTED" => 56,
        "CONDSEC_NOT_FINISHED" => 59,
        "EXT_SUBSET_NOT_FINISHED" => 60,
        "SEPARATOR_REQUIRED" => 66,
        "NMTOKEN_REQUIRED" => 67,
        "URI_REQUIRED" => 70,
        "PUBID_REQUIRED" => 71,
        "CONDSEC_INVALID" => 83,
        "VALUE_REQUIRED" => 84,
        "ENTITY_LOOP" | "RESOURCE_LIMIT" => 89,
        "WAR_SPACE_VALUE" => 102,
        "NOT_WELL_BALANCED" => 85,
        "ENTITY_BOUNDARY" => 90,
        "URI_FRAGMENT" => 92,
        "CONDSEC_INVALID_KEYWORD" => 95,
        "INVALID_ENCODING" => 81,
        "MISSING_ENCODING" => 101,
        "VERSION_MISMATCH" => 109,
        "NAME_TOO_LONG" => 110,
        "DTD_DUP_TOKEN" => 541,
        "ENTITY_CHAR_ERROR" => 87,
        "ENTITY_PE_INTERNAL" => 88,
        "UNDECLARED_ENTITY" => 26,
        "WAR_UNDECLARED_ENTITY" => 27,
        "UNPARSED_ENTITY" => 28,
        "ENTITY_IS_EXTERNAL" => 29,
        "STRING_NOT_STARTED" => 33,
        "STRING_NOT_CLOSED" => 34,
        "LT_IN_ATTRIBUTE" => 38,
        "UNSUPPORTED_ENCODING" => 32,
        "ENCODER" => 1544,
        "CONVERSION_FAILED" => 6003,
        "ATTRIBUTE_NOT_STARTED" => 39,
        "ATTRIBUTE_NOT_FINISHED" => 40,
        "ATTRIBUTE_WITHOUT_VALUE" => 41,
        "ATTRIBUTE_REDEFINED" => 42,
        "COMMENT_NOT_FINISHED" => 45,
        "PI_NOT_STARTED" => 46,
        "PI_NOT_FINISHED" => 47,
        "XMLDECL_NOT_FINISHED" => 57,
        "DOCTYPE_NOT_FINISHED" => 61,
        "MISPLACED_CDATA_END" => 62,
        "CDATA_NOT_FINISHED" => 63,
        "RESERVED_XML_NAME" => 64,
        "SPACE_REQUIRED" | "attributes" => 65,
        "NAME_REQUIRED" => 68,
        "GT_REQUIRED" => 73,
        "EQUAL_REQUIRED" => 75,
        "TAG_NAME_MISMATCH" => 76,
        "TAG_NOT_FINISHED" => 77,
        "STANDALONE_VALUE" => 78,
        "INVALID_URI" => 91,
        "ENCODING_NAME" => 79,
        "HYPHEN_IN_COMMENT" => 80,
        "VERSION_MISSING" => 96,
        "WAR_UNKNOWN_VERSION" => 97,
        "WAR_NS_URI" => 99,
        "WAR_NS_URI_RELATIVE" => 100,
        "UNKNOWN_VERSION" => 108,
        "NS_ERR_XML_NAMESPACE" => 200,
        "NS_ERR_UNDEFINED_NAMESPACE" => 201,
        "NS_ERR_QNAME" => 202,
        "NS_ERR_ATTRIBUTE_REDEFINED" => 203,
        "NS_ERR_COLON" => 205,
        "DTD_ATTRIBUTE_DEFAULT" => 500,
        "DTD_ATTRIBUTE_REDEFINED" => 501,
        "DTD_ELEM_REDEFINED" => 509,
        "DTD_ID_REDEFINED" => 513,
        "DTD_MULTIPLE_ID" => 520,
        "DTD_XMLID_VALUE" => 539,
        "DTD_XMLID_TYPE" => 540,
        _ => 1, // XML_ERR_INTERNAL_ERROR
    }
}

/// C's `%.50s`: at most 50 bytes, here without cutting a character.
fn first_50(text: &str) -> &str {
    let mut end = text.len().min(50);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

impl Parser {
    /// The place of the first wrong bytes in [`Parser::input`], while that is the document.
    fn wrong_bytes_at(&self) -> Option<usize> {
        self.place_in_input(self.wrong_bytes.as_ref()?.at)
    }

    /// Where the character `at` of the document stands in [`Parser::input`], while that is the document.
    pub(super) fn place_in_input(&self, mut at: usize) -> Option<usize> {
        if self.in_ext_subset || self.in_entity_content() {
            return None;
        }
        let mut expanded: Vec<_> = self.expanded_text.iter().collect();
        expanded.sort_unstable_by_key(|r| r.start);
        for r in expanded {
            if r.start <= at {
                at += r.len();
            }
        }
        Some(at)
    }

    /// The error about wrong bytes, once the parser has read what stands before `read`.
    pub(super) fn report_wrong_bytes(&mut self, read: usize) {
        let Some(at) = self.wrong_bytes_at().filter(|at| *at < read) else {
            return;
        };
        let Some(wrong) = self.wrong_bytes.as_mut().filter(|w| !w.reported) else {
            return;
        };
        wrong.reported = true;
        let message = wrong.message.clone();
        let here = std::mem::replace(&mut self.pos, at);
        self.record("INVALID_CHAR", message, false);
        self.pos = here;
    }

    /// The source line and the caret for a place in `text`, whose bytes are ISO-8859-1 from
    /// `latin1` on. A byte order mark belongs to the first line, though the text lacks it.
    fn context_rows(text: &[char], at: usize, latin1: Option<usize>, mark: bool) -> Vec<String> {
        let (source, caret) = crate::runtime::parser_context(text, at, latin1, mark);
        vec![source, caret]
    }

    /// Keep one record. The first fatal one always counts: it makes the parse fail.
    pub(super) fn push_diag(&mut self, mut diag: ParseDiag) {
        if self.is_about_the_cut() {
            self.diag_kept = false;
            return;
        }
        self.find_wrong_bytes(diag.pos);
        // These are found without a look at the character (parser.c:10844, :10855, :2369, :9122).
        let unseen = diag.code.starts_with("DOCUMENT_E")
            || matches!(
                diag.code,
                "ATTRIBUTE_NOT_STARTED" | "attributes" | "GT_REQUIRED"
            )
            || diag.msg.starts_with("xmlParseCharRef")
            || diag.msg.ends_with("problem parsing attributes");
        self.report_wrong_bytes((diag.pos + 1).saturating_sub(usize::from(unseen)));
        let first_fatal = diag.fatal && !self.diag.iter().any(|d| d.fatal);
        if diag.fatal && !self.context.broken {
            self.context.broken = true;
            let around = self.waiting.last().map_or(0, |outer| outer.open);
            self.context.entered = self.open.len().saturating_sub(around) as i64;
        }
        if diag.level() > 1 {
            self.context.last_error = diag.code;
        }
        let warning = diag.level() == 1;
        let same = |d: &&ParseDiag| (d.level() == 1) == warning;
        if self.diag.iter().filter(same).count() < MAX_REPORTS || first_fatal {
            if let Some(place) = self.place_behind_the_cut(&diag) {
                diag.place = Some(place);
            } else if self.in_dtd {
                let of_parser = diag.head.starts_with("parser");
                diag.place = Some(Box::new(self.place_in_dtd(of_parser)));
            } else if self.in_entity_content() {
                diag.place = Some(Box::new(self.place_in_document(&diag)));
            }
            self.diag.push(diag);
            self.diag_kept = true;
        } else {
            self.diag_kept = false;
        }
    }

    /// Remember that `len` characters of an entity's text were put in at the cursor, just past
    /// the reference. Text put into such a text makes that one longer.
    pub(super) fn note_expanded(&mut self, len: usize) {
        let (pos, reference) = (self.pos, self.pos.saturating_sub(1));
        match self
            .expanded_text
            .iter_mut()
            .find(|r| r.contains(&reference))
        {
            Some(outer) => outer.end += len,
            None => self.expanded_text.push(pos..pos + len),
        }
    }

    /// Whether there was a fatal error in the document or the entity being read
    /// (`!ctxt->wellFormed`).
    pub(super) fn is_broken(&self) -> bool {
        let unreported = self.wrong_bytes.as_ref().is_some_and(|w| !w.reported);
        self.context.broken || (unreported && self.wrong_bytes_at().is_some_and(|at| at < self.pos))
    }

    /// Whether anything but warnings was recorded (`ctxt->errNo`).
    pub(super) fn has_errors(&self) -> bool {
        !self.context.last_error.is_empty()
    }

    /// Note the places of the records so far, before the input is another one.
    pub(super) fn settle_places(&mut self) {
        for at in self.ns_flushed..self.diag.len() {
            if self.diag[at].place.is_none() {
                let place = self.place_in_document(&self.diag[at]);
                self.diag[at].place = Some(Box::new(place));
            }
        }
    }

    /// Record an error at the current place after which libxml2 reads on.
    pub(super) fn carry_on(&mut self, code: &'static str, msg: String) -> Result<(), Error> {
        self.carry_on_named(code, msg, None, 0)
    }

    /// [`Parser::carry_on`] for a message that shows a name or a number.
    pub(super) fn carry_on_named(
        &mut self,
        code: &'static str,
        msg: String,
        name: Option<&str>,
        number: usize,
    ) -> Result<(), Error> {
        self.record(code, msg, false);
        self.name_last([name.map(str::to_owned), None, None], number);
        Ok(())
    }

    /// An error after which libxml2 stops for good.
    pub(super) fn give_up(&mut self, code: &'static str, msg: &str) -> Error {
        self.fail(code, msg.to_string())
    }

    /// The input the parser reads from: the document, a parameter entity, or the external subset.
    pub(super) fn input_id(&self) -> usize {
        self.pe_stack.last().map_or(0, |f| f.id)
    }

    /// The error about a piece of the DTD that started in the input `started` and ends in
    /// another one, which breaks the document (XML 1.0, "Proper Declaration/PE Nesting").
    pub(super) fn same_input(&mut self, started: usize, what: &str) -> Result<(), Error> {
        if self.input_id() == started {
            return Ok(());
        }
        self.carry_on("ENTITY_BOUNDARY", format!("{what} in the same entity"))
    }

    /// Record a warning or an error that leaves the document well-formed.
    pub(super) fn note(
        &mut self,
        head: &'static str,
        code: &'static str,
        msg: String,
        names: [Option<&str>; 3],
    ) {
        self.push_diag(ParseDiag {
            code,
            msg,
            pos: self.pos,
            at: self.pos,
            blank_after_msg: false,
            head: head.into(),
            fatal: false,
            names: names.map(|n| n.map(str::to_owned)),
            number: 0,
            place: None,
        });
    }

    /// Record a validity error about the attributes of a start tag, which ended at `pos`. The
    /// message names the element when the C code hands it over.
    pub(super) fn note_validity(
        &mut self,
        pos: usize,
        element: Option<&str>,
        code: &'static str,
        msg: String,
        name: &str,
    ) {
        self.push_diag(ParseDiag {
            code,
            msg,
            pos,
            at: pos,
            blank_after_msg: false,
            head: match element {
                Some(element) => format!("element {element}: validity error").into(),
                None => "validity error".into(),
            },
            fatal: false,
            names: [Some(name.to_owned()), None, None],
            number: 0,
            place: None,
        });
    }

    /// Where the parser stands in the DTD, as `xmlReportError` shows it (error.c:246-385). In the
    /// text of an internal parameter entity, which has no file name, the place is the one of the
    /// reference, and the text of the entity follows.
    pub(super) fn place_in_dtd(&self, of_parser: bool) -> DiagPlace {
        let line_at =
            |text: &[char], at: usize| 1 + text[..at].iter().filter(|c| **c == '\n').count();
        // The inputs on libxml2's stack from the inside out: name, text and cursor. The one a
        // reference is in stands right behind it.
        let mut resume = self.pos;
        let mut inputs = Vec::new();
        for f in self.pe_stack.iter().rev() {
            let at = f.text.len().saturating_sub(f.end.saturating_sub(resume));
            let file = f.uri.as_deref().filter(|_| f.external);
            inputs.push((file, std::borrow::Cow::Borrowed(&f.text[..]), at));
            resume = resume.max(f.end);
            if inputs.len() == 2 {
                break;
            }
        }
        let of_document = inputs.len() < 2 && !self.in_ext_subset;
        if inputs.len() < 2 {
            let mut text = Vec::new();
            let mut from = 0;
            for r in &self.expanded_text {
                text.extend_from_slice(&self.input[from..r.start]);
                from = r.end;
            }
            text.extend_from_slice(&self.input[from..]);
            let at = text.len().saturating_sub(self.input.len() - resume);
            inputs.push((self.file_uri.as_deref(), text.into(), at));
        }
        let shown = usize::from(inputs[0].0.is_none() && inputs.len() > 1);
        let (file, text, at) = &inputs[shown];
        // The document is the last one here, unless there are more than were looked at.
        let latin1 = self.wrong_bytes.as_ref().map(|w| w.at);
        let of_document = of_document && shown + 1 == inputs.len();
        let latin1 = latin1.filter(|_| of_document);
        let from = self.shown_from.min(*at);
        let from = if of_document { from } else { 0 };
        let latin1 = latin1.map(|l| l.saturating_sub(from));
        let marked = of_document && self.marked && from == 0;
        let mut context = Self::context_rows(&text[from..], *at - from, latin1, marked);
        if shown == 1 {
            let (_, text, at) = &inputs[0];
            if of_parser {
                context.push(format!("Entity: line {}: ", line_at(text, *at)));
            }
            let (source, caret) = crate::runtime::parser_warning_context(text, *at);
            context.extend([source, caret]);
        }
        DiagPlace {
            file: file.map(str::to_owned),
            line: line_at(text, *at),
            column: 1 + text[..*at].iter().rev().take_while(|c| **c != '\n').count(),
            context,
        }
    }

    /// Give one record to this thread's sink, or return its rows when there is none.
    pub(super) fn deliver(&self, d: &ParseDiag) -> Vec<String> {
        let place = match &d.place {
            Some(place) => DiagPlace::clone(place),
            None => self.place_in_document(d),
        };
        let Some(sink) = crate::runtime::current_bare_sink() else {
            return crate::runtime::parser_error_rows(d, place);
        };
        let mut names = d.names.clone();
        let mut message = format!("{}\n", d.msg);
        if d.blank_after_msg {
            // parser.c:452-456: the text after the colon brings its own line end along.
            names[0] = d.msg.split_once(": ").map(|(_, info)| format!("{info}\n"));
            message.push('\n');
        }
        let number = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
        sink(crate::runtime::BareLine::Parser(
            &crate::runtime::ParserError {
                head: d.head.to_string(),
                level: d.level(),
                code: error_number(d.code),
                file: place.file,
                line: number(place.line),
                column: number(place.column),
                message,
                names,
                number: number(d.number),
                context: place.context,
            },
        ));
        Vec::new()
    }

    /// The place of an error outside the DTD, in the current input.
    pub(super) fn place_in_document(&self, d: &ParseDiag) -> DiagPlace {
        // The replacement text of entities stands in our input, but not in the file.
        let expanded = |pos: usize| {
            let before = self.expanded_text.iter().filter(move |r| r.end <= pos);
            pos - before.map(|r| r.len()).sum::<usize>()
        };
        let (mut pos, mut at) = (d.pos, d.at);
        let mut latin1 = self.wrong_bytes_at();
        let marked = self.marked && !self.in_ext_subset && !self.in_entity_content();
        let mut without = Vec::new();
        let around = self.expanded_text.iter().any(|r| r.contains(&d.pos));
        let input: &[char] = if self.expanded_text.is_empty() || around {
            &self.input
        } else {
            let mut from = 0;
            for r in &self.expanded_text {
                without.extend_from_slice(&self.input[from..r.start]);
                from = r.end;
            }
            without.extend_from_slice(&self.input[from..]);
            (pos, at) = (expanded(pos), expanded(at));
            latin1 = latin1.map(&expanded);
            &without
        };
        let shown = pos.min(input.len());
        let from = match self.in_entity_content() || self.in_ext_subset {
            true => 0,
            false => self.shown_from.min(shown),
        };
        let latin1 = latin1.map(|l| l.saturating_sub(from));
        let marked = marked && from == 0;
        let before = &input[..at.min(input.len())];
        let line = 1 + before.iter().filter(|c| **c == '\n').count();
        DiagPlace {
            file: match &self.context.entity_file {
                Some(file) => file.clone(),
                None => self.file_uri.clone(),
            },
            line,
            column: 1 + before.iter().rev().take_while(|c| **c != '\n').count(),
            context: Self::context_rows(&input[from..], shown - from, latin1, marked),
        }
    }

    /// The character at `at` as `xmlCurrentChar` gives it, with the place it stands at: a
    /// carriage return before a line feed is stepped over.
    fn char_from(&self, at: usize) -> (Option<char>, usize) {
        match self.char_at(at) {
            Some('\r') if self.char_at(at + 1) == Some('\n') => (Some('\n'), at + 1),
            Some('\r') => (Some('\n'), at),
            c => (c, at),
        }
    }

    /// The character at `at`, if the current input reaches that far.
    fn char_at(&self, at: usize) -> Option<char> {
        self.input[..self.limit].get(at).copied()
    }

    fn sequence_at(&self, at: usize, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(i, c)| self.char_at(at + i) == Some(c))
    }

    /// `xmlParseCharDataInternal` and `xmlParseCharDataComplex` (parser.c:4391-4626) over a
    /// text that holds `]]>` or a character XML forbids.
    pub(super) fn report_text(&mut self) -> Result<(), Error> {
        const CDATA_END: &str = "Sequence ']]>' not allowed in content";
        let mut start = self.pos;
        let mut i = start;
        loop {
            match self.char_at(i) {
                Some(']') if self.sequence_at(i, "]]>") => {
                    // :4457-4462: the text before is shown from its start, but line and
                    // column are already those of the bracket.
                    self.pos = start;
                    self.carry_on("MISPLACED_CDATA_END", CDATA_END.into())?;
                    if let Some(last) = self.diag.last_mut().filter(|_| self.diag_kept) {
                        last.at = i;
                        if last.place.take().is_some() {
                            self.settle_places();
                        }
                    }
                    self.pos = i + 1;
                    return Ok(());
                }
                Some('\r') if self.char_at(i + 1) == Some('\n') => {
                    start = i + 1;
                    i += 2;
                }
                Some('<' | '&') | None => {
                    self.pos = i;
                    return Ok(());
                }
                Some('\t' | '\n' | ' '..='\x7f') => i += 1,
                Some(_) => {
                    start = i;
                    break;
                }
            }
        }
        self.pos = start;
        loop {
            match self.peek() {
                None | Some('<' | '&') => return Ok(()),
                Some(c) if !is_char(c as u32) => {
                    self.forbidden_char("PCDATA invalid Char value", c)?;
                    self.pos += 1;
                    return Ok(());
                }
                Some(_) => {
                    if self.peek_is("]]>") {
                        self.carry_on("MISPLACED_CDATA_END", CDATA_END.into())?;
                    }
                    self.pos += 1;
                }
            }
        }
    }

    /// What `xmlCurrentChar` says about a character that can't be in a document
    /// (parserInternals.c:775, :784). It says nothing about the ASCII ones but NUL.
    pub(super) fn report_char(&mut self, c: char) {
        let value = c as usize;
        let wrong = self.wrong_bytes.as_ref().is_some_and(|w| w.reported);
        if !wrong && (value == 0 || value > 0x7F) && !is_char(c as u32) {
            let message = format!("Char 0x{value:X} out of allowed range");
            self.record("INVALID_CHAR", message, false);
            self.name_last([None, None, None], value);
        }
    }

    /// [`Parser::report_char`] for the character a name or a value stopped at.
    pub(super) fn report_stop(&mut self) {
        if let Some(c) = self.peek() {
            self.report_char(c);
        }
    }

    /// Whether the input ends here for a check that takes a NUL for the end, as `RAW != 0` does
    /// (parser.c:9853, :10435).
    pub(super) fn at_nul(&self) -> bool {
        self.input.get(self.pos).is_none_or(|c| *c == '\0')
    }

    fn forbidden_char(&mut self, text: &str, c: char) -> Result<(), Error> {
        self.report_char(c);
        let value = c as usize;
        self.carry_on_named("INVALID_CHAR", format!("{text} {value}"), None, value)
    }

    /// `xmlParseCDSect` (parser.c:9751-9841) over a section that has no end.
    pub(super) fn report_cdata(&mut self) -> Result<(), Error> {
        let mut held = ['\0'; 2];
        for slot in &mut held {
            let (c, at) = self.char_from(self.pos);
            self.pos = at;
            match c.filter(|c| is_char(*c as u32)) {
                Some(c) => *slot = c,
                None => {
                    self.report_stop();
                    // The table of messages has no entry for this code (:424).
                    let msg = "Unregistered error message".to_string();
                    return self.carry_on("CDATA_NOT_FINISHED", msg);
                }
            }
            self.pos += 1;
        }
        let mut read = String::new();
        loop {
            let (c, at) = self.char_from(self.pos);
            self.pos = at;
            match c {
                Some(c) if is_char(c as u32) && (held != [']', ']'] || c != '>') => {
                    read.push(held[0]);
                    held = [held[1], c];
                    self.pos += 1;
                }
                _ => break,
            }
        }
        self.report_stop();
        let msg = format!("CData section not finished\n{}", first_50(&read));
        self.carry_on_named("CDATA_NOT_FINISHED", msg, Some(&read), 0)
    }

    /// `xmlParseComment` (parser.c:4859-5023) over the body of a comment with `--` inside, a
    /// character XML forbids or no end.
    pub(super) fn report_comment(&mut self) -> Result<(), Error> {
        let mut read: Option<String> = None;
        let mut i = self.pos;
        loop {
            match self.char_at(i) {
                Some('\t' | '\n' | ' '..=',' | '.'..='\x7f') => {
                    i += 1;
                    continue;
                }
                _ if i > self.pos => {
                    let run = &self.input[self.pos..i];
                    read.get_or_insert_default().extend(run);
                    self.pos = i;
                }
                _ => {}
            }
            if self.sequence_at(i, "\r\n") {
                self.pos = i + 1;
                i += 2;
            } else if self.sequence_at(i, "-->") {
                self.pos = i + 3;
                return Ok(());
            } else if self.sequence_at(i, "--") {
                let msg = match &read {
                    Some(text) => {
                        format!("Double hyphen within comment: <!--{}", first_50(text))
                    }
                    None => "Double hyphen within comment".to_string(),
                };
                self.carry_on_named("HYPHEN_IN_COMMENT", msg, read.as_deref(), 0)?;
                i += 2;
            } else if self.sequence_at(i, "-") {
                i += 1;
            } else {
                return self.report_comment_slowly(read.unwrap_or_default());
            }
        }
    }

    /// `xmlParseCommentComplex` (parser.c:4730-4843), from the first character that is not
    /// plain ASCII.
    fn report_comment_slowly(&mut self, mut read: String) -> Result<(), Error> {
        const INVALID: &str = "xmlParseComment: invalid xmlChar value";
        let mut held = ['\0'; 2];
        for slot in &mut held {
            let (c, at) = self.char_from(self.pos);
            self.pos = at;
            match c {
                None | Some('\0') => return self.open_comment(None),
                Some(c) if !is_char(c as u32) => return self.forbidden_char(INVALID, c),
                Some(c) => *slot = c,
            }
            self.pos += 1;
        }
        if matches!(self.peek(), None | Some('\0')) {
            return self.open_comment(None);
        }
        loop {
            let (c, at) = self.char_from(self.pos);
            self.pos = at;
            let Some(c) = c.filter(|c| *c != '\0') else {
                return self.open_comment(Some(&read));
            };
            if !is_char(c as u32) {
                return self.forbidden_char(INVALID, c);
            }
            if held == ['-', '-'] {
                if c == '>' {
                    self.pos += 1;
                    return Ok(());
                }
                let msg = "Comment must not contain '--' (double-hyphen)".to_string();
                self.carry_on("HYPHEN_IN_COMMENT", msg)?;
            }
            read.push(held[0]);
            held = [held[1], c];
            self.pos += 1;
        }
    }

    fn open_comment(&mut self, read: Option<&str>) -> Result<(), Error> {
        self.report_stop();
        let msg = match read {
            Some(text) => format!("Comment not terminated \n<!--{}", first_50(text)),
            None => "Comment not terminated".to_string(),
        };
        self.carry_on_named("COMMENT_NOT_FINISHED", msg, read, 0)
    }
}
