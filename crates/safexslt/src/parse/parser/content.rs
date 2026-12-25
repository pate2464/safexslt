//! The document around and inside the elements: XML declaration, text, CDATA, comments and processing instructions (libxml2 parser.c).

use super::elements::OpenTag;
use super::*;

impl Parser {
    // -- document -----------------------------------------------------------

    pub(super) fn parse_document(&mut self) -> Result<(), Error> {
        if self.at_nul() {
            // parser.c:10435-10438 — `if (CUR == 0) xmlFatalErr(ctxt,
            // XML_ERR_DOCUMENT_EMPTY, NULL)`, i.e. the message TABLE's text
            // (error.c:1175 "Document is empty") at offset 0 (probe B1/B9: line 1,
            // an EMPTY window and the caret at column 0).
            return Err(self.fail("DOCUMENT_EMPTY", "Document is empty".to_string()));
        }
        // The XML declaration is only honoured at byte 0 (parser.c:10442).
        if self.peek_is("<?xml") && self.peek_at(5).is_some_and(is_blank) {
            self.parse_xml_decl()?;
            self.skip_blanks();
        }
        self.parse_misc()?;
        if self.peek_is("<!DOCTYPE") {
            self.parse_doctype()?;
            // parser.c:10487-10490: the external subset is loaded after the
            // DOCTYPE (internal subset included) and before the trailing Misc.
            // DTDLOAD gates the load (xmlSAX2ExternalSubset, 2.11.9 SAX2.c:377:
            // `loadsubset != 0`) — without it the DOCTYPE is parsed but the
            // SYSTEM file is never read.
            if self.opts.dtdload && !self.is_broken() {
                self.in_dtd = true;
                self.load_external_subset()?;
                self.in_dtd = false;
            }
            self.parse_misc()?;
        }
        if self.peek() != Some('<') {
            // parser.c:10501-10505 — `GROW; if (RAW != '<') xmlFatalErrMsg(ctxt,
            // XML_ERR_DOCUMENT_EMPTY, "Start tag expected, '<' not found\n")`,
            // raised just past the prolog Misc, so `cur` is the first non-blank
            // char or EOF (probe B2/B8/B11: all three fatal AT EOF, so the window
            // is empty and the caret sits at column 0).
            return Err(self.fail(
                "DOCUMENT_EMPTY: start tag expected, '<' not found",
                "Start tag expected, '<' not found".to_string(),
            ));
        }
        self.parse_element()?;
        self.parse_misc()?;
        self.report_wrong_bytes(self.pos);
        // parser.c:10855 looks for a NUL to find the end.
        let more = self.input.get(self.pos).is_some_and(|c| *c != '\0');
        if more || (self.cut.is_some() && self.pos >= self.input.len()) {
            // parser.c:10514 `xmlParserCheckEOF(ctxt, XML_ERR_DOCUMENT_END)` →
            // parserInternals.c:672-675 raises with `in->cur` wherever the parser
            // stopped, and the message is the table's (error.c:1178 "Extra content
            // at the end of the document"). `xmlParseMisc` has already eaten the
            // trailing blanks, so `cur` is the first non-blank char (probe B3-B7,
            // B12: the window is THAT line and the caret its column).
            return Err(self.fail(
                "DOCUMENT_END: extra content after document element",
                "Extra content at the end of the document".to_string(),
            ));
        }
        // The END-TAG sites RECORD and CONTINUE, so a document can
        // reach here with diags recorded and no error raised. libxml2 answers -1
        // on `!wellFormed` (parser.c:10856-10859), so the FIRST FATAL diag IS
        // the failure — which keeps every single-block shape byte-identical.
        // The `xmlNsErr` road is NOT fatal (`nsWellFormed`, not
        // `wellFormed`), so a document carrying only those parses and its rows
        // are reported by [`Parser::report_ns_rows`] on the success road.
        if let Some(first) = self.diag.iter().find(|d| d.fatal) {
            return Err(xml(first.code));
        }
        Ok(())
    }

    pub(super) fn parse_xml_decl(&mut self) -> Result<(), Error> {
        // "Not mentioned", until the declaration says it (parser.c:10550).
        self.prolog.standalone = -2;
        if self.start_xml_decl()? {
            return Ok(());
        }
        let encoding = self.parse_encoding_decl()?;
        self.prolog.encoding.clone_from(&encoding);
        // parser.c:10392-10405.
        let wide = |name: &String| {
            ["UTF-16", "UTF16"]
                .iter()
                .any(|w| w.eq_ignore_ascii_case(name))
        };
        if self.unconverted && encoding.as_ref().is_some_and(wide) {
            let msg = "Document labelled UTF-16 but has UTF-8 content".to_string();
            self.carry_on("INVALID_ENCODING", msg)?;
        }
        // parser.c:10617 looks at `input->encoding`, which UTF-8 and UTF-16 never set.
        let named = encoding.is_some_and(|name| {
            !["UTF-8", "UTF8", "UTF-16", "UTF16"]
                .iter()
                .any(|native| native.eq_ignore_ascii_case(&name))
        });
        if named && self.declaration_decides {
            self.shown_from = self.pos;
        }
        if named && !self.peek().is_some_and(is_blank) {
            if self.match_literal("?>") {
                return Ok(());
            }
            self.carry_on("SPACE_REQUIRED", "Blank needed here".to_string())?;
        }
        self.parse_sd_decl()?;
        self.skip_blanks();
        if self.match_literal("?>") {
            return Ok(());
        }
        let msg = "parsing XML declaration: '?>' expected".to_string();
        self.carry_on("XMLDECL_NOT_FINISHED", msg)?;
        while let Some(c) = self.peek() {
            self.bump();
            if c == '>' {
                break;
            }
        }
        Ok(())
    }

    /// `<?xml` (the caller saw the blank after it) and the version; true when the declaration
    /// ends there.
    fn start_xml_decl(&mut self) -> Result<bool, Error> {
        for _ in 0..5 {
            self.bump();
        }
        self.skip_blanks();
        self.read_version()?;
        if !self.peek().is_some_and(is_blank) {
            if self.match_literal("?>") {
                return Ok(true);
            }
            self.carry_on("SPACE_REQUIRED", "Blank needed here".to_string())?;
        }
        Ok(false)
    }

    /// The version of the XML declaration, which has to be there (parser.c:10566-10593).
    fn read_version(&mut self) -> Result<(), Error> {
        let Some(version) = self.parse_version_info()? else {
            let msg = "Malformed declaration expecting version".to_string();
            return self.carry_on("VERSION_MISSING", msg);
        };
        if version != "1.0" {
            let msg = format!("Unsupported version '{version}'");
            if version.starts_with("1.") {
                self.note(
                    "parser warning",
                    "WAR_UNKNOWN_VERSION",
                    msg,
                    [Some(&version), None, None],
                );
            } else {
                self.carry_on_named("UNKNOWN_VERSION", msg, Some(&version), 0)?;
            }
        }
        self.doc_version = version;
        Ok(())
    }

    /// The failure of a document in an encoding nobody can read. libxml2 stops right after the
    /// name in the declaration (parser.c:10434-10437). `None`: a mistake before it keeps the
    /// name from being read at all.
    pub(super) fn refuse_encoding(&mut self, name: &str) -> Option<Error> {
        if self.start_xml_decl().ok()? || self.parse_encoding_decl().ok()?.is_none() {
            return None;
        }
        let message = format!("Unsupported encoding {name}");
        self.record("UNSUPPORTED_ENCODING", message, false);
        self.name_last([Some(name.to_string()), None, None], 0);
        Some(self.diag_error(xml("UNSUPPORTED_ENCODING")))
    }

    /// `=` and the opening quote of a value in the declaration; `None` was reported.
    fn open_declared(&mut self) -> Result<Option<char>, Error> {
        self.skip_blanks();
        if self.peek() != Some('=') {
            self.carry_on("EQUAL_REQUIRED", "expected '='".to_string())?;
            return Ok(None);
        }
        self.bump();
        self.skip_blanks();
        match self.peek() {
            Some(c) if c == '"' || c == '\'' => {
                self.bump();
                Ok(Some(c))
            }
            _ => {
                let msg = "String not started expecting ' or \"".to_string();
                self.carry_on("STRING_NOT_STARTED", msg)?;
                Ok(None)
            }
        }
    }

    /// The closing quote of a value in the declaration.
    fn close_declared(&mut self, quote: char) -> Result<bool, Error> {
        if self.peek() == Some(quote) {
            self.bump();
            return Ok(true);
        }
        let msg = "String not closed expecting \" or '".to_string();
        self.carry_on("STRING_NOT_CLOSED", msg)?;
        Ok(false)
    }

    /// VersionInfo ::= S 'version' Eq ('"VersionNum"' | "'VersionNum'")
    /// (xmlParseVersionInfo, 2.11.9 parser.c:10227). Returns the version
    /// string, or None when NO fatal was raised but no version string could be
    /// read: the `version` keyword is absent, or the VersionNum is malformed
    /// but its quote closes (xmlParseVersionNum returns NULL silently for a
    /// number without a '.', parser.c:10176-10186 — probed: a TextDecl
    /// `version="1"` is accepted as the default "1.0"). The callers decide:
    /// the document XMLDecl fatals VERSION_MISSING on None (parser.c:10567),
    /// the TextDecl defaults to "1.0" (parser.c:6929-6931).
    pub(super) fn parse_version_info(&mut self) -> Result<Option<String>, Error> {
        if !self.match_literal("version") {
            return Ok(None);
        }
        let Some(quote) = self.open_declared()? else {
            return Ok(None);
        };
        let version = self.parse_version_num();
        self.close_declared(quote)?;
        Ok(version)
    }

    /// VersionNum = digit '.' digit* (parser.c:9905).
    pub(super) fn parse_version_num(&mut self) -> Option<String> {
        let start = self.pos;
        if !self.peek().is_some_and(|c| c.is_ascii_digit()) {
            return None;
        }
        self.bump();
        if self.peek() != Some('.') {
            return None;
        }
        self.bump();
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
        }
        Some(self.slice(start))
    }

    /// EncodingDecl ::= S 'encoding' Eq (("'" EncName "'" | '"' EncName '"')).
    /// Returns the name when there is one. Its format is
    /// validated (EncName: first char alpha, then [A-Za-z0-9._-]); the actual
    /// encoding was already resolved from the raw bytes before decoding.
    pub(super) fn parse_encoding_decl(&mut self) -> Result<Option<String>, Error> {
        self.skip_blanks();
        if !self.match_literal("encoding") {
            return Ok(None);
        }
        let Some(quote) = self.open_declared()? else {
            return Ok(None);
        };
        let name = self.parse_enc_name()?;
        let closed = self.close_declared(quote)?;
        Ok(name.filter(|_| closed))
    }

    pub(super) fn parse_enc_name(&mut self) -> Result<Option<String>, Error> {
        let start = self.pos;
        if !self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.carry_on("ENCODING_NAME", "Invalid XML encoding name".to_string())?;
            return Ok(None);
        }
        self.bump();
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
        {
            self.bump();
        }
        Ok(Some(self.slice(start)))
    }

    /// SDDecl ::= S 'standalone' Eq (("'" ('yes'|'no') "'" | '"' ('yes'|'no') '"')).
    /// Optional.
    pub(super) fn parse_sd_decl(&mut self) -> Result<(), Error> {
        self.skip_blanks();
        if !self.match_literal("standalone") {
            return Ok(());
        }
        let Some(quote) = self.open_declared()? else {
            return Ok(());
        };
        if self.match_literal("yes") {
            self.standalone = true;
            self.prolog.standalone = 1;
        } else if self.match_literal("no") {
            self.prolog.standalone = 0;
        } else {
            let msg = "standalone accepts only 'yes' or 'no'".to_string();
            self.carry_on("STANDALONE_VALUE", msg)?;
        }
        self.close_declared(quote)?;
        Ok(())
    }

    /// Misc ::= Comment | PI | S (parser.c:10373). Document-level only.
    pub(super) fn parse_misc(&mut self) -> Result<(), Error> {
        loop {
            self.skip_blanks();
            self.look()?;
            if self.peek_is("<?") {
                self.parse_pi()?;
            } else if self.peek_is("<!--") {
                self.parse_comment()?;
            } else {
                break;
            }
        }
        Ok(())
    }
}

impl Parser {
    // -- content ------------------------------------------------------------

    /// Content up to the end tag of the element around it, or the end of the text.
    pub(super) fn parse_content(&mut self) -> Result<(), Error> {
        self.read_content(Vec::new())
    }

    /// Content, inside the elements `tags`: up to the end of the outermost of them, or like
    /// [`Self::parse_content`] without any. The open elements are in a list instead of recursion,
    /// because `--huge` allows any depth.
    pub(super) fn read_content(&mut self, mut tags: Vec<OpenTag>) -> Result<(), Error> {
        let inside = !tags.is_empty();
        loop {
            if self.at_content_end()? {
                let Some(tag) = tags.pop() else {
                    return Ok(());
                };
                self.end_element(tag)?;
                if inside && tags.is_empty() {
                    return Ok(());
                }
            } else if self.peek() == Some('<') {
                if self.peek_at(1) == Some('?') {
                    self.parse_pi()?;
                } else if self.peek_is("<![CDATA[") {
                    self.parse_cdata()?;
                } else if self.peek_is("<!--") {
                    let read = self.parse_comment();
                    self.go_on(read, ())?;
                } else {
                    tags.extend(self.start_element()?);
                }
            } else if self.peek() == Some('&') {
                self.parse_reference()?;
            } else {
                self.parse_text()?;
            }
        }
    }

    /// Whether the content ends here: at an end tag, a NUL or the end of the text.
    fn at_content_end(&mut self) -> Result<bool, Error> {
        self.look()?;
        if self.wrong_bytes.is_some() {
            self.report_wrong_bytes(self.pos);
        }
        if self.pos >= self.input.len() {
            if let Some(byte) = self.cut.filter(|_| !self.in_entity_content()) {
                // parser.c:4615.
                let msg = format!("Incomplete UTF-8 sequence starting with {byte:02X}");
                self.carry_on_named("INVALID_CHAR", msg, None, usize::from(byte))?;
            }
            return Ok(true);
        }
        Ok(self.at_nul() || self.peek_is("</"))
    }

    /// XML 2.11 line-ending normalization while collecting character data: every literal CR becomes
    /// one LF, and the LF of a CRLF pair is absorbed — so "\r\n" and a lone "\r" both yield a
    /// single "\n". Spec: "translating both the two-character sequence #xD #xA and any #xD that is
    /// not followed by #xA to a single #xA character" (xml-1.0 §2.11). The oracle probe confirms
    /// the uniform rule — including a lone CR and a CR after non-ASCII — so this is NOT the
    /// parser.c fast/complex-path split the task text describes (that predicts a preserved lone CR;
    /// the probe refutes it). Charrefs are decoded by their own paths and keep any CR they produce.
    /// `c` is the already-peeked char (validated by the caller).
    pub(super) fn push_char_nl(&mut self, buf: &mut String, c: char) {
        buf.push(if c == '\r' { '\n' } else { c });
        self.bump();
        if c == '\r' && self.peek() == Some('\n') {
            self.bump();
        }
    }

    /// Character data (xmlParseCharDataInternal/Complex, parser.c:4570). Stops at
    /// '<' and '&'; [`Parser::report_text`] takes over at `]]>` and at a forbidden character. Merged into a preceding
    /// text node by `Document::push_text`. Literal CRs are normalized to LF
    /// (XML 2.11) via [`Parser::push_char_nl`].
    ///
    /// A run with nothing the loop would treat specially is copied whole by
    /// the scan-ahead fast path (the attr-value shape): ONE exactly-sized
    /// allocation instead of the loop's per-char pushes and doubling growth.
    pub(super) fn parse_text(&mut self) -> Result<(), Error> {
        let parent = self.current_parent();
        let start = self.pos;
        // Fast path: scan ahead to the first character the loop below treats
        // specially — '<'/'&' end the run, a CR needs line-ending
        // normalization, ']]>' is MISPLACED_CDATA_END and a non-IS_CHAR is
        // INVALID_CHAR. When the run ends at '<', '&' or the input end with
        // none of those inside, the loop would push every character verbatim
        // and bump once per character, so the answer is the same string with
        // ONE exactly-sized allocation instead of the doubling growth (runs
        // average 6.9 chars in a DocBook closure, so a 5-8-char run costs
        // two allocations there). Everything else stays on the untouched
        // slow loop below — it re-reads the same characters and gives the
        // same answers (normalized CR, or the fatal).
        let scan = self.pos;
        let mut k = 0;
        let mut pure = true;
        for (i, &c) in self.input[scan..].iter().enumerate() {
            if c == '<' || c == '&' {
                break;
            }
            if c == '\r'
                || !is_char(c as u32)
                || (c == ']'
                    && self.input.get(scan + i + 1) == Some(&']')
                    && self.input.get(scan + i + 2) == Some(&'>'))
            {
                pure = false;
                break;
            }
            k += 1;
        }
        if self.is_cut() {
            // Plain ASCII is read without a look at each character.
            let run = &self.input[scan..scan + k];
            if let Some(wide) = run.iter().position(|c| !c.is_ascii()) {
                self.pos = scan + k;
                self.look_from(scan + wide)?;
                self.pos = scan;
            }
        }
        if pure {
            let mut buf = String::with_capacity(k);
            buf.extend(self.input[scan..scan + k].iter().copied());
            self.pos = scan + k;
            if !buf.is_empty() {
                self.push_text_from(parent, buf, start)?;
            }
            return Ok(());
        }
        let mut buf = String::new();
        while let Some(c) = self.peek() {
            if c == '<' || c == '&' {
                break;
            }
            if c == ']' && self.peek_at(1) == Some(']') && self.peek_at(2) == Some('>') {
                self.pos = start;
                return self.report_text();
            }
            if !is_char(c as u32) {
                self.pos = start;
                return self.report_text();
            }
            self.push_char_nl(&mut buf, c);
        }
        if !buf.is_empty() {
            self.push_text_from(parent, buf, start)?;
        }
        Ok(())
    }

    pub(super) fn parse_cdata(&mut self) -> Result<(), Error> {
        let start = self.pos;
        for _ in 0..9 {
            self.bump(); // '<![CDATA['
        }
        let parent = self.current_parent();
        let mut buf = String::new();
        let too_much = self.too_much_at(self.pos);
        loop {
            self.look()?;
            if self.pos >= too_much {
                return Err(self.too_much());
            }
            if buf.len() > self.accum_limit() {
                let msg = "CData section too big found".to_string();
                return self.carry_on("CDATA_NOT_FINISHED", msg);
            }
            let Some(c) = self.peek().filter(|c| is_char(*c as u32)) else {
                self.pos = start + 9;
                return self.report_cdata();
            };
            if c == ']' && self.peek_at(1) == Some(']') && self.peek_at(2) == Some('>') {
                let end = self.pos;
                self.pos += 2;
                self.look_from(end)?;
                self.pos += 1;
                // NOCDATA merges into a preceding text node, and
                // xmlSAX2Text's append path never re-stamps (:2582-2658).
                self.push_parsed_text(parent, buf)?;
                return Ok(());
            }
            // NOCDATA merges CDATA into text, so the same XML 2.11 line-ending
            // normalization applies to CDATA content (probe-confirmed).
            self.push_char_nl(&mut buf, c);
        }
    }

    pub(super) fn parse_comment(&mut self) -> Result<(), Error> {
        for _ in 0..4 {
            self.bump(); // '<!--'
        }
        let parent = self.current_parent();
        let buf = self.scan_comment_content()?;
        let c = self.doc.push_comment(parent, &buf);
        self.stamp(c);
        Ok(())
    }

    /// Comment body, called just after '<!--' (so the internal-subset parser
    /// can share it: DTD comments are parsed then dropped, since libxml2 sends
    /// them to the DTD node — SAX2.c:895 — not the document tree).
    pub(super) fn scan_comment_content(&mut self) -> Result<String, Error> {
        let start = self.pos;
        let mut buf = String::new();
        self.look()?;
        let mut plain = true;
        loop {
            plain = plain && self.peek().is_some_and(|c| c.is_ascii());
            if !plain || self.peek() == Some('-') {
                self.look()?;
            }
            let Some(c) = self.peek().filter(|c| is_char(*c as u32)) else {
                self.pos = start;
                self.report_comment()?;
                return Ok(buf);
            };
            if c == '-' && self.peek_at(1) == Some('-') {
                if self.peek_at(2) == Some('>') {
                    let end = self.pos;
                    self.pos += 2;
                    if !plain {
                        self.look_from(end)?;
                    }
                    self.pos += 1;
                    return Ok(buf);
                }
                self.pos = start;
                self.report_comment()?;
                return Ok(buf);
            }
            // XML 2.11 line-ending normalization applies to comment content too
            // (oracle-probed): every literal CR becomes one LF. The DTD
            // internal-subset caller drops the content, so normalizing it is safe.
            self.push_char_nl(&mut buf, c);
            // libxml2's comment cap (parser.c:4797-4802 and :4950-4955, `len > maxLength`): a body
            // past TEXT_MAX fatals "Comment too big found" and NO comment node is created. The
            // scan's SHRINK keeps the lookup window from firing, so this content cap is the one
            // that decides. Probed: content of exactly TEXT_MAX answers rc 0, one byte more rc 6.
            if buf.len() > self.accum_limit() {
                let msg = "Comment too big found".to_string();
                self.carry_on("COMMENT_NOT_FINISHED", msg)?;
                return Ok(buf);
            }
        }
    }

    pub(super) fn parse_pi(&mut self) -> Result<(), Error> {
        let parent = self.current_parent();
        let (target, content) = self.parse_pi_content()?;
        let p = self.doc.push_pi(parent, &target, content.as_deref());
        self.stamp(p);
        Ok(())
    }

    /// PI body from '<' onwards (shared with the internal-subset parser, where
    /// the PI goes to the DTD node and is dropped). Returns (target, content);
    /// `None` content means `?>` came right after the target.
    pub(super) fn parse_pi_content(&mut self) -> Result<(String, Option<String>), Error> {
        const BOUNDARY: &str = "PI declaration doesn't start and stop";
        let input = self.input_id();
        self.bump(); // '<'
        self.bump(); // '?'
        let Some(target) = self.parse_name_looking()? else {
            self.carry_on("PI_NOT_STARTED", "xmlParsePI : no target name".to_string())?;
            return Ok((String::new(), None));
        };
        // The target check RECORDS and does NOT abort, so the PI
        // body is still consumed and the walk goes on (see the method's doc).
        self.check_pi_target(&target);
        if self.peek_is("?>") {
            self.bump();
            self.bump();
            return Ok((target, None));
        }
        // xmlSkipBlankChars takes references in the text of a parameter entity (parser.c:2121).
        let blanks = if self.pe_stack.is_empty() {
            self.skip_blanks()
        } else {
            self.skip_blanks_pe()?
        };
        if blanks == 0 {
            let msg = format!("ParsePI: PI {target} space expected");
            self.carry_on_named("SPACE_REQUIRED", msg, Some(&target), 0)?;
        }
        let mut buf = String::new();
        let too_much = self.too_much_at(self.pos);
        loop {
            self.look()?;
            if self.pos >= too_much {
                return Err(self.too_much());
            }
            let Some(c) = self.peek().filter(|c| is_char(*c as u32)) else {
                self.report_stop();
                let msg = format!("ParsePI: PI {target} never end ...");
                self.carry_on_named("PI_NOT_FINISHED", msg, Some(&target), 0)?;
                return Ok((target, None));
            };
            if c == '?' && self.peek_at(1) == Some('>') {
                self.same_input(input, BOUNDARY)?;
                self.bump();
                self.bump();
                return Ok((target, Some(buf)));
            }
            // XML 2.11 line-ending normalization applies to PI content too
            // (oracle-probed): every literal CR becomes one LF. Leading
            // blanks (incl. CR) were already consumed by skip_blanks above. The
            // DTD internal-subset caller drops the content, so this is safe.
            self.push_char_nl(&mut buf, c);
            if buf.len() > self.accum_limit() {
                let msg = format!("PI {target} too big found");
                self.carry_on_named("PI_NOT_FINISHED", msg, Some(&target), 0)?;
                return Ok((target, None));
            }
        }
    }

    /// PI target checks (`xmlParsePITarget`, parser.c:5041-5072). The three
    /// characters `x`/`m`/`l` (any case) open the reserved road:
    ///
    /// * exactly `xml`, all lower case (:5049-5053) fatals `XML_ERR_RESERVED_XML_NAME` with the
    ///   `xmlFatalErrMsg` text "XML declaration allowed only at the start of the document" — the
    ///   THREE-row shape;
    /// * any other THREE-byte spelling (`<?XML?>`, `<?Xml?>`, `<?xMl?>`) falls
    ///   into `else if (name[3] == 0)` (:5054-5056), which is `xmlFatalErr(ctxt,
    ///   code, NULL)` — the `%s\n` road with NO `info`, so the message comes from
    ///   error.c's TABLE (parser-2.11.9.c:331-333, "Invalid PI name"), still
    ///   THREE rows.
    ///
    /// Everything longer that starts with `xml` (`<?xmlfoo?>`, `<?XML-foo?>`)
    /// misses the W3C PI list and only WARNS (:5063-5065) — an unported message,
    /// A colon in the target raises `xmlNsErr(XML_NS_ERR_COLON)`
    /// (:5067-5069, ERROR level, the `namespace error :` head) — the road, probe J1.
    ///
    /// This method RECORDS and does NOT abort. `xmlFatalErrMsg`
    /// only clears `wellFormed`, `xmlParsePI` goes on to consume the PI body and
    /// `xmlParseMisc`'s loop keeps turning, so a document prints one block per
    /// reserved PI plus whatever the walk reaches next (probe G1 answers TWO,
    /// G5 THREE, and I2 fires from inside the internal subset). The FIRST diag is
    /// what [`Parser::parse_document`] turns into the failure.
    pub(super) fn check_pi_target(&mut self, target: &str) {
        let bytes = target.as_bytes();
        // parser.c:5044-5047 tests `name[0]`, `name[1]` and `name[2]` against
        // both cases, so a name shorter than three characters never enters.
        let opens_reserved = match bytes {
            [c0, c1, c2, ..] => {
                c0.eq_ignore_ascii_case(&b'x')
                    && c1.eq_ignore_ascii_case(&b'm')
                    && c2.eq_ignore_ascii_case(&b'l')
            }
            _ => false,
        };
        if opens_reserved {
            if target == "xml" {
                // parser.c:5051-5053, the `xmlFatalErrMsg` road: `cur` is already
                // just past the target name, because `xmlParseName` consumed it.
                self.record(
                    "RESERVED_XML_NAME",
                    "XML declaration allowed only at the start of the document".to_string(),
                    false,
                );
                return;
            }
            if bytes.len() == 3 {
                // parser.c:5054-5056 — `else if (name[3] == 0)`, i.e. a THREE-byte
                // name that is not all lower case (`<?XML?>`, `<?Xml?>`, `<?xMl?>`).
                // `xmlFatalErr(ctxt, code, NULL)` takes the `%s\n` road, so the
                // message is the TABLE's text for the same code.
                self.record("RESERVED_XML_NAME", "Invalid PI name".to_string(), false);
            } else if !["xml-stylesheet", "xml-model"].contains(&target) {
                let msg = "xmlParsePITarget: invalid name prefix 'xml'".to_string();
                self.note("parser warning", "RESERVED_XML_NAME", msg, [None; 3]);
            }
        }
        // parser.c:5067-5069: ANY target holding a colon raises `xmlNsErr(XML_NS_ERR_COLON, "colons
        // are forbidden from PI names '%s'\n")`, ERROR level, so the parse CONTINUES and the
        // stylesheet check still runs. Probed N7 and `probe2.py` P8: the caret is column 9 of
        // `<?xsl:foo?>`, i.e. just past the target (`xmlParseName` consumed it) — which is exactly
        // `self.pos` here.
        if target.contains(':') {
            self.record_ns(
                self.pos,
                "NS_ERR_COLON",
                format!("colons are forbidden from PI names '{target}'"),
                [Some(target.to_string()), None, None],
            );
        }
    }
}
