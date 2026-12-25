//! Text, references, scripts, comments, processing instructions and the DOCTYPE (HTMLparser.c).

use super::*;

/// What [`HtmlCtx::parse_comment`] reads at once.
#[derive(Clone, Copy)]
struct CommentChar {
    c: char,
    number: u32,
    length: usize,
}

impl HtmlCtx {
    /// `xmlSAX2Text`'s XML_MAX_TEXT_LENGTH gate (2.11.9 SAX2.c:2610-2614) —
    /// true when GROWING the text node under `node` by `len` bytes would take
    /// it past [`max_length`]. The C then records "xmlSAX2Characters: huge text
    /// node" (`xmlSAX2ErrMemory`, XML_ERR_NO_MEMORY at the XML_ERR_ERROR level)
    /// and halts the parser (SAX2.c:60-68): the chunk is DROPPED, the node keeps
    /// its old content and the rest is lost. htmlParseCharDataInternal (:3206) hands over 1000-byte
    /// chunks, so a run of at least TEXT_MAX bytes ends at exactly TEXT_MAX.
    ///
    /// Only a MERGE is gated: with nothing mergeable the C takes the
    /// `lastChild == NULL` branch (:2566-2581), which stores `len` with NO check
    /// — a single chunk over the cap is kept in full. `cdata` picks the node
    /// kind the C's `coalesceText` (:2583-2586) compares against
    /// (`lastChild->type == type`); our CDATA nodes carry `cdata`, so
    /// `n.cdata == cdata` IS that test. The C's `ctxt->nodemem != 0` guard
    /// (:2587) and its `INT_MAX` overflow check (:2606) are both unreachable
    /// here: nodemem is only ever -1 or len+1, and nodelen never passes TEXT_MAX.
    ///
    /// XML_PARSE_HUGE raises the limit.
    pub(super) fn huge_text(&mut self, node: NodeId, len: usize, cdata: bool) -> bool {
        let last = match self.doc.children(node).last().copied() {
            Some(id) => id,
            None => return false,
        };
        let old = {
            let n = self.doc.get(last);
            match n.kind {
                NodeKind::Text if n.cdata == cdata => match n.value.as_deref() {
                    Some(v) => v.len(),
                    None => 0,
                },
                _ => return false,
            }
        };
        if old + len > max_length() {
            self.stop(code::NO_MEMORY, "xmlSAX2Characters: huge text node");
            return true;
        }
        false
    }

    /// The tree side of `xmlSAX2Characters` → `xmlSAX2Text` (SAX2.c:2492/2670) with XML_TEXT_NODE:
    /// append `text` under the current element, coalescing with the last child when it is a text
    /// node. Probed: a run mixing text, char refs and entity refs ends up as ONE text node.
    /// `ctxt->node == NULL` → the text is DROPPED (xmlSAX2Text returns). A merge past [`max_length`]
    /// is dropped too ([`Self::huge_text`]).
    pub fn sax_characters(&mut self, text: &str) {
        // NO blanket muting here. The C emits every run
        // the content loop flushed before the halt; only the OPEN run at the halt
        // is dropped ([`Self::parse_char_data_internal`]) and the halt's own lone
        // `<` is silent (the content loop's `<` branch). Char refs and the lone-`<`
        // branch reach the tree through here.
        let node = match self.cur() {
            Some(n) => n,
            None => return,
        };
        if self.huge_text(node, text.len(), false) {
            return;
        }
        // `xmlSAX2Text` stamps ONLY when it CREATES the node
        // (xmlSAX2TextNode, SAX2.c:1924-1934); the append and coalesce paths
        // (:2582-2658) never re-stamp, so a run merged into an existing text
        // node keeps the stamp of the run that created it. The cursor is at the
        // character that ended the run (`<`, `&` or the end), which is where the
        // C fires `characters` from — htmlParseCharDataInternal :3225/:3254.
        let last = self.doc.children(node).last().copied();
        let created = self.doc.push_text(node, text);
        if last != Some(created) {
            self.stamp(created);
        }
    }

    /// `areBlanks` (HTMLparser.c:2397) — may this character run be IGNORED?
    /// Only an all-IS_BLANK_CH run can be; the answer then depends on what
    /// FOLLOWS it (`CUR`) and on the open element. With `keep_blanks` the C's
    /// two branches differ only in whether htmlCheckParagraph runs, and the
    /// run that reaches the [`tables::ALLOW_PCDATA`] checks has a tag that is
    /// neither NULL nor html/head — where check_paragraph is a no-op anyway.
    pub(super) fn are_blanks(&self, buf: &str) -> bool {
        if !buf.bytes().all(is_blank_ch) {
            return false;
        }
        // CUR == 0 (:2406) → ignorable; CUR != '<' → NOT ignorable (text
        // follows). A literal NUL byte reads as the terminator, so it takes the
        // first arm — see [`Self::at_end`].
        if self.at_end() {
            return true;
        }
        match self.cur_byte() {
            Some(c) if c != b'<' => return false,
            _ => {}
        }
        let name = match self.name() {
            None => return true,
            Some(n) => n,
        };
        if name == "html" || name == "head" {
            return true;
        }
        // "Only strip CDATA children of the body tag for strict HTML DTDs"
        // (HTMLparser.c:2415-2423) is NOT ported, and it is unobservable rather
        // than merely deferred: it can only fire with `ctxt->name == "body"`,
        // where htmlCheckParagraph is a no-op anyway (body is not one of
        // NO_CONTENT_ELEMENTS), and `keepBlanks` is always 1 for xsltproc
        // (XML_PARSE_NOBLANKS is not in XSLT_PARSE_OPTIONS), so both branches
        // end in the same `characters()` call. A DOCTYPE whose PUBLIC id IS one
        // of the two strict ids therefore changes nothing here.
        let node = match self.cur() {
            None => return false,
            Some(n) => n,
        };
        // `lastChild`, skipping trailing comments (the C walks ->prev; our
        // children are in document order, so prev is the previous entry).
        let last = self
            .doc
            .children(node)
            .iter()
            .rev()
            .copied()
            .find(|&c| self.doc.get(c).kind != NodeKind::Comment);
        match last {
            None => {
                let n = self.doc.get(node);
                if n.kind != NodeKind::Element && n.value.is_some() {
                    return false;
                }
                !tables::ALLOW_PCDATA.contains(&name)
            }
            Some(c) => {
                let n = self.doc.get(c);
                if n.kind == NodeKind::Text && !n.cdata {
                    return false;
                }
                !tables::ALLOW_PCDATA.contains(&n.name.as_str())
            }
        }
    }

    /// `htmlParseCharData` (HTMLparser.c:3271) — the content loop's text
    /// branch: consume the run up to the next '<', '&' or the end and hand it
    /// to the tree ([`Self::parse_char_data_internal`]).
    pub fn parse_char_data(&mut self) {
        self.parse_char_data_internal(None);
    }

    /// `htmlParseCharDataInternal` (HTMLparser.c:3187). `readahead` is the
    /// push parser's carry-over char (htmlParseTryOrFinish :5927); the path
    /// xsltproc uses (htmlReadFile/htmlReadFd → htmlParseDocument) never has
    /// one. The C's `ctxt->token` is 0 there too (only the push parser sets it),
    /// so the loop's `token == '<'` / `token == '&'` arms are dead.
    pub(super) fn parse_char_data_internal(&mut self, readahead: Option<char>) {
        let mut buf = String::new();
        // The C's `nbchar` counts the COPIED bytes only (HTMLparser.c:3203-3206), and the
        // IS_CHAR-rejected value takes the ERROR branch (:3199-3204) — it is NOT copied, so it does
        // not count toward a flush block. A [`raw_marker_keep`](crate::serialize::raw_marker_keep)
        // pair stands for exactly such a byte, so neither half may count; skipping them is also
        // what keeps a pair from being SPLIT across two flushes, which would leave a stray prefix
        // in the tree (probed b-999a-sur / probe3).
        let mut copied = 0usize;
        let mut pair_head = false;
        if let Some(c) = readahead {
            buf.push(c);
            copied += c.len_utf8();
        }
        // `cur != 0` (:3198) ends the run, and only at the REAL end: a NUL byte
        // before it comes back as ' ' from cur_char (htmlCurrentChar :429).
        while let Some(c) = self.cur_char() {
            if c == '<' || c == '&' {
                break;
            }
            if is_char(c as u32) {
                if let Some(char) = self.no_char_here(c) {
                    self.error_char("Invalid char in CDATA", char);
                }
                if self.source.half == Some(self.pos) {
                    // A character of one byte is copied as it is (HTMLparser.c:330-332).
                    buf.push_str(&crate::serialize::raw_marker(c as u8));
                } else {
                    buf.push(c);
                }
            } else {
                // XML_ERR_INVALID_CHAR "Invalid char in CDATA 0x%X" — the char
                // is NOT copied (probe ctrl.html: `a\x01b` → the text is "ab").
                self.error_char("Invalid char in CDATA", c as u32);
            }
            self.pos += c.len_utf8();
            if is_char(c as u32) {
                if pair_head {
                    // the pair's byte half: the C copied nothing for it
                    pair_head = false;
                } else if c == crate::serialize::KEEP_PREFIX && self.pair_byte_at_cursor() {
                    pair_head = true;
                } else {
                    copied += c.len_utf8();
                }
            }
            if copied >= BIG_BUFFER_SIZE {
                self.flush_text(&buf);
                buf.clear();
                copied = 0;
                self.shrink();
            }
        }
        if self.halted {
            // `if (ctxt->instate == XML_PARSER_EOF) return;` (HTMLparser.c:3233): the run that was
            // being read is lost.
            return;
        }
        if !buf.is_empty() {
            self.flush_text(&buf);
        }
    }

    /// One buffered chunk to the tree (HTMLparser.c:3210-3226 / 3239-3255) —
    /// the C's whole `if (sax && !disableSAX)` guard, then the areBlanks split.
    ///
    /// The keep markers go first ([`drop_keep`]): the C never copies the
    /// U+DC00..U+DFFF it decodes, so a chunk made of nothing else stays EMPTY
    /// and the `nbchar != 0` guard (:3233) emits NO node — not even the implied
    /// `<p>` [`Self::check_paragraph`] would have opened.
    pub(super) fn flush_text(&mut self, buf: &str) {
        if self.halted || self.disable_sax {
            // `disableSAX` — either the nodePush depth halt (xmlHaltParser:
            // instate=EOF AND disableSAX=1) or the mute-only flag
            // (`xmlNextChar`'s INVALID_CHAR arm). Either way the C's whole
            // `if (sax && !disableSAX)` guard (:3212 / :3241) covers the areBlanks
            // split, so check_paragraph does NOT run either.
            return;
        }
        let buf = drop_keep(buf);
        if buf.is_empty() {
            return;
        }
        if self.are_blanks(&buf) {
            if self.keep_blanks {
                self.sax_characters(&buf);
            }
            // else: xmlSAX2IgnorableWhitespace (SAX2.c:2685) is a NO-OP → dropped.
        } else {
            self.check_paragraph();
            self.sax_characters(&buf);
        }
    }

    /// `htmlParseReference` (HTMLparser.c:4263) — a char ref or an entity in CONTENT. It never
    /// makes a Reference node: every branch ends in `characters()`, preceded by htmlCheckParagraph
    /// (probed: the whole run coalesces into ONE text node).
    pub fn parse_reference(&mut self) {
        if self.cur_byte() != Some(b'&') {
            return;
        }
        if self.nxt(1) == Some(b'#') {
            let value = self.scan_char_ref();
            if value == 0 {
                // "invalid xmlChar value" / "value too large": nothing is emitted
                // (probe charref0.html: `&#0;x` → the text node is just "x").
                return;
            }
            // The C re-encodes the code point as UTF-8 by hand; the value passed
            // IS_CHAR, so it is a valid scalar.
            if let Some(c) = char::from_u32(value) {
                self.check_paragraph();
                self.sax_characters(&c.to_string());
            }
            return;
        }
        let (name, value) = self.scan_entity_ref();
        let name = match name {
            None => {
                // XML_ERR_NAME_REQUIRED "no name" — `&` at a non-name char or at
                // the end: "&" is emitted and the '&' stays consumed (probe
                // ampEOF.html: `a&` → the text is "a&").
                self.check_paragraph();
                self.sax_characters("&");
                return;
            }
            Some(n) => n,
        };
        match value {
            Some(v) => {
                // Every table value is a valid scalar (asserted in the tests).
                if let Some(c) = char::from_u32(v) {
                    self.check_paragraph();
                    self.sax_characters(&c.to_string());
                }
            }
            None => {
                // Unknown entity (or a value <= 0): "&" + the name — and the ';'
                // was NOT consumed (:2913), so the content loop emits it as text
                // (probe entonly.html: `&foo;` → one text node "&foo;").
                self.check_paragraph();
                self.sax_characters("&");
                self.sax_characters(&name);
            }
        }
    }

    /// `htmlSkipBogusComment` (HTMLparser.c:2537) — a `<!` that is neither a
    /// comment nor a DOCTYPE (the content loop's branch, b-vii): XML_HTML_
    /// INCORRECTLY_OPENED_COMMENT (fatal, recorded) and everything up to AND
    /// INCLUDING the '>' is consumed (or the end of the input).
    ///
    /// The C's loop is `do { c = CUR; if (c == 0) break; NEXT; } while (c != '>')` (:2543-2548): a
    /// MIDDLE NUL byte ends the scan WITHOUT being consumed — the cursor stays ON it and the
    /// content loop's fifth case (:4908) then ends the parse, dropping everything after it (probed:
    /// `<!bogus\0>tail` → the document is EMPTY, "tail" never becomes text).
    pub fn skip_bogus_comment(&mut self) {
        self.error(
            code::INCORRECTLY_OPENED_COMMENT,
            "Incorrectly opened comment",
        );
        let start = self.pos;
        loop {
            if self.at_end() {
                // CUR == 0 — the real end or a middle NUL (:2545).
                break;
            }
            let c = self.cur_byte().expect("checked above");
            self.skip_byte();
            if c == b'>' {
                break;
            }
        }
        self.raw_ranges.push((start, self.pos));
    }

    // ---- Comment + PI ----------------------------------------

    /// `htmlParseComment` (HTMLparser.c:3461) — a `<!--` in the content.
    ///
    /// The guard is four bytes: `<`, `!`, `-`, `-`. Anything else is NOT a
    /// comment, nothing happens and no error is recorded (the content loop then
    /// takes another branch — b-vii).
    ///
    /// The body is a three-char sliding window (q, r, cur) with a one-char
    /// lookahead (next): q is the oldest char read, `cur` is the one at the
    /// cursor, and each iteration appends `q` — so the content always trails the
    /// cursor by three chars. Two shapes end it early and both still emit a node:
    /// `<!-->` / `<!--->` (COMMENT_ABRUPTLY_ENDED, "Comment abruptly ended") and
    /// `<!--a--!>` (COMMENT_NOT_FINISHED, "Comment incorrectly closed by '--!>'").
    /// Reaching the end of the input WITHOUT a closing `>` (COMMENT_NOT_FINISHED,
    /// "Comment not terminated") emits NO node at all.
    ///
    /// Every error is recorded in `fatal` and never rejects: htmlDoRead hands
    /// back whatever tree was built.
    pub fn parse_comment(&mut self) {
        if self.cur_byte() != Some(b'<')
            || self.nxt(1) != Some(b'!')
            || self.nxt(2) != Some(b'-')
            || self.nxt(3) != Some(b'-')
        {
            return;
        }
        self.pos += 4; // SKIP(4)
        let mut buf = String::new();
        let q0 = match self.comment_char() {
            Some(c) => c,
            None => {
                self.comment_not_terminated("");
                return;
            }
        };
        if q0.c == '>' {
            // "Comment abruptly ended" — the `<!->` shape; the node IS emitted.
            self.error(code::COMMENT_ABRUPTLY_ENDED, "Comment abruptly ended");
            self.comment_finished(&buf, Some('>'));
            return;
        }
        self.pos += q0.length;
        let r0 = match self.comment_char() {
            Some(c) => c,
            None => {
                self.comment_not_terminated("");
                return;
            }
        };
        if q0.c == '-' && r0.c == '>' {
            self.error(code::COMMENT_ABRUPTLY_ENDED, "Comment abruptly ended");
            self.comment_finished(&buf, Some('>'));
            return;
        }
        self.pos += r0.length;
        // (q, r) are Some for the whole loop: r0 was checked above and the shift
        // only ever takes values that were.
        let mut q = q0;
        let mut r = r0;
        let mut cur = self.comment_char();
        while let Some(c) = cur {
            if c.c == '>' && r.c == '-' && q.c == '-' {
                break;
            }
            self.pos += c.length;
            let next = self.comment_char();
            if q.c == '-' && r.c == '-' && c.c == '!' && next.is_some_and(|n| n.c == '>') {
                let msg = "Comment incorrectly closed by '--!>'";
                self.error(code::COMMENT_NOT_FINISHED, msg);
                cur = next;
                break;
            }
            // q is copied, NOT cur — the three-char lag. A char that fails
            // IS_CHAR raises INVALID_CHAR and is dropped from the content.
            if is_char(q.number) {
                buf.push(q.c);
            } else {
                self.error_char("Invalid char in comment", q.number);
            }
            if buf.len() > max_length() {
                // No node at all.
                self.error(code::COMMENT_NOT_FINISHED, "comment too long");
                return;
            }
            q = r;
            r = c;
            cur = next;
        }
        self.comment_finished(&buf, cur.map(|cur| cur.c));
    }

    /// The character at the cursor and its length. A number that is no character comes as U+0000 and the number,
    /// which is what the comment has to complain about.
    fn comment_char(&mut self) -> Option<CommentChar> {
        let c = self.cur_char()?;
        Some(match self.no_char_here(c) {
            Some(number) => CommentChar {
                c: '\0',
                number,
                length: no_char_length(number),
            },
            None => CommentChar {
                c,
                number: u32::from(c),
                length: c.len_utf8(),
            },
        })
    }

    /// The message shows the first 50 bytes of the comment.
    fn comment_not_terminated(&mut self, buf: &str) {
        let mut end = buf.len().min(50);
        while !buf.is_char_boundary(end) {
            end -= 1;
        }
        let msg = format!("Comment not terminated \n<!--{}", &buf[..end]);
        self.error_named(code::COMMENT_NOT_FINISHED, msg, buf);
    }

    /// The `finished:` label of [`HtmlCtx::parse_comment`].
    ///
    /// `instate == XML_PARSER_EOF` (the nodePush depth halt) frees the buffer and
    /// returns with NO node and NO error. Unreachable from the content loop (it
    /// breaks on that state first), kept because the driver calls this in two
    /// other places too.
    pub(super) fn comment_finished(&mut self, buf: &str, cur: Option<char>) {
        if self.halted {
            return;
        }
        if cur == Some('>') {
            self.next(); // NEXT past the closing '>'
            self.sax_comment(buf);
        } else {
            self.comment_not_terminated(buf);
        }
    }

    /// `htmlParsePI` (HTMLparser.c:3342) — a `<?` in the content.
    ///
    /// The guard is two bytes: `<`, `?`. Anything else does NOTHING — no error,
    /// no cursor move (the content loop then takes another branch — b-vii).
    ///
    /// The target is scanned by `htmlParseName`, which is CASE-SENSITIVE and NOT
    /// `htmlParseHTMLName`: `<?XML foo?>` keeps the target "XML" (probe
    /// c15.html). No target at all is PI_NOT_STARTED and emits no node.
    ///
    /// A `>` right after the target gives a PI whose content is NULL, which
    /// serializes as `<?target?>`; any other content — even an empty one from
    /// `<?foo >` — is non-NULL and serializes as `<?target content?>` (probes
    /// c13/c14.html). The content keeps the trailing `?`: `<?foo?>` yields
    /// "?", and a missing blank after the target raises SPACE_REQUIRED but does
    /// not stop the parse.
    pub fn parse_pi(&mut self) {
        if self.cur_byte() != Some(b'<') || self.nxt(1) != Some(b'?') {
            return;
        }
        self.pos += 2; // SKIP(2)
        let target = match self.scan_name() {
            Some(t) => t,
            None => {
                self.error(code::PI_NOT_STARTED, "PI is not started correctly");
                return;
            }
        };
        if self.cur_byte() == Some(b'>') {
            self.pos += 1;
            self.sax_pi(&target, None);
            return;
        }
        let mut buf = String::new();
        // `cur = CUR` reads a BYTE, so at the end of the input IS_BLANK(0) is
        // false and the error is raised.
        if !self.cur_byte().is_some_and(is_blank_ch) {
            let msg = format!("ParsePI: PI {target} space expected");
            self.error_named(code::SPACE_REQUIRED, msg, &target);
        }
        self.skip_blanks();
        while let Some(c) = self.cur_char() {
            if c == '>' {
                break;
            }
            if is_char(u32::from(c)) {
                if let Some(char) = self.no_char_here(c) {
                    self.error_char("Invalid char in processing instruction", char);
                }
                buf.push(c);
            } else {
                self.error_char("Invalid char in processing instruction", u32::from(c));
            }
            if buf.len() > max_length() {
                // No node at all.
                let msg = format!("PI {target} too long");
                self.error_named(code::PI_NOT_FINISHED, msg, &target);
                return;
            }
            self.pos += c.len_utf8();
        }
        if self.halted {
            return;
        }
        if self.cur_char() == Some('>') {
            self.pos += 1;
            self.sax_pi(&target, Some(&buf));
        } else {
            // No node.
            let msg = format!("ParsePI: PI {target} never end ...");
            self.error_named(code::PI_NOT_FINISHED, msg, &target);
        }
    }

    /// The tree side of `xmlSAX2Comment` (SAX2.c:2767).
    ///
    /// Unlike [`HtmlCtx::tree_start`] there is NO "parent = the first child"
    /// fallback: with no open element the comment goes straight under the
    /// DOCUMENT (probe c1.html: `<!-- hello --><p>x</p>` puts the comment before
    /// html). The C's `xmlAddSibling` arm is dead because `ctxt->node` only ever
    /// holds element nodes, and the `inSubset` arms belong to b-vi.
    pub(super) fn sax_comment(&mut self, content: &str) {
        // The C's guard sits on the CALLBACK (:3564-3567), not on the scan: the
        // `NEXT` past the closing '>' still runs.
        if self.halted || self.disable_sax {
            return;
        }
        let content = drop_keep(content);
        let root = self.doc.root();
        let parent = self.cur().unwrap_or(root);
        let node = self.doc.push_comment(parent, &content);
        // `xmlSAX2Comment` stamps from `ctxt->input->line`
        // (SAX2.c:2780-2787), and the C consumes the closing '>' BEFORE the
        // callback (:3563-3567), so the answer is the line the `-->` ends on.
        self.stamp(node);
    }

    /// The tree side of `xmlSAX2ProcessingInstruction` (SAX2.c:2703) — the same
    /// shape as [`HtmlCtx::sax_comment`], and `content` stays `None` for a
    /// `<?target>` so the serializer writes `<?target?>`.
    pub(super) fn sax_pi(&mut self, target: &str, content: Option<&str>) {
        // The C's guard is on the callback (:3371-3376 / :3436-3441).
        if self.halted || self.disable_sax {
            return;
        }
        let content = content.map(drop_keep);
        let root = self.doc.root();
        let parent = self.cur().unwrap_or(root);
        let node = self.doc.push_pi(parent, target, content.as_deref());
        // `xmlSAX2ProcessingInstruction` stamps from
        // `ctxt->input->line` (SAX2.c:2720-2727); the C skips the closing '>'
        // (:3433) before the callback (:3440), so the answer is the line the
        // `?>` ends on.
        self.stamp(node);
    }

    // ---- DOCTYPE ---------------------------------------------

    /// The content loop's / htmlParseDocument's DOCTYPE guard (:5017-5021 and :4414-4417): `<!`
    /// followed by the seven letters DOCTYPE, compared THROUGH `toupper`, so `<!doctype` and
    /// `<!DoCtYpE` are detected too. The check is STRICT about position: `<! DOCTYPE html>` (a
    /// space at NXT(2)) is NOT a DOCTYPE — the content loop takes the bogus-comment branch instead
    /// (probe d15.html, "Incorrectly opened comment", same tree).
    pub fn at_doctype(&self) -> bool {
        self.cur_byte() == Some(b'<') && self.nxt(1) == Some(b'!') && self.keyword_at(2, b"DOCTYPE")
    }

    /// The C's `(UPPER == 'S') && (UPP(1) == 'Y') && ...` shape (:3296/:3310):
    /// `word` compared through `toupper`, starting at `pos + offset`. Past the
    /// end of the input the C reads the NUL terminator, which never matches.
    pub(super) fn keyword_at(&self, offset: usize, word: &[u8]) -> bool {
        word.iter().enumerate().all(
            |(i, &want)| matches!(self.nxt(offset + i), Some(c) if c.to_ascii_uppercase() == want),
        )
    }

    /// `htmlParseDocTypeDecl` (HTMLparser.c:3673) — a `<!DOCTYPE` in the input.
    ///
    /// The CALLER has already detected it (:5022 from htmlParseDocument, :4421
    /// from the content loop's misplaced branch), so this checks nothing: it
    /// skips the nine bytes of `<!DOCTYPE`, the blanks, the name, an optional
    /// external ID and then demands a `>`. Anything else raises
    /// DOCTYPE_NOT_FINISHED and the cursor is moved to the NEXT `>` — which is
    /// why the internal-subset shape matters: `<!DOCTYPE html [<!ENTITY x
    /// "y">]>` stops at the `>` INSIDE the entity declaration and the leftover
    /// `]>` becomes text (probe d4.html → `<p>]&gt;</p>`).
    ///
    /// The name is `htmlParseName` (CASE-SENSITIVE, and NULL when it runs to the
    /// END OF INPUT — probe e8.html), a missing name raises NAME_REQUIRED and
    /// parsing continues with a NULL name.
    ///
    /// Every error is recorded in `fatal`; none rejects (the error model above).
    pub fn parse_doc_type_decl(&mut self) {
        self.pos += 9; // SKIP(9) — `<!DOCTYPE` is known to be there
        self.skip_blanks();

        let name = match self.scan_name() {
            Some(n) => Some(n),
            None => {
                let msg = "htmlParseDocTypeDecl : no DOCTYPE name !";
                self.error(code::NAME_REQUIRED, msg);
                None
            }
        };
        self.skip_blanks();

        // The extent the encoding driver excludes from its flow scan: all behind the name is
        // scanned with the raw `CUR` macro, so a non-ASCII byte there never reaches
        // htmlCurrentChar.
        let start = self.pos;
        let (system_id, public_id) = self.parse_external_id();
        self.skip_blanks();

        if self.cur_byte() != Some(b'>') {
            self.error(code::DOCTYPE_NOT_FINISHED, "DOCTYPE improperly terminated");
            // "Ignore bogus content" (:3713): `while ((CUR != 0) && (CUR != '>') && instate != EOF)
            // NEXT;` — a MIDDLE NUL byte ends the scan WITHOUT being consumed (the cursor stays ON
            // it), so everything after it is dropped by the content loop's fifth case (probed:
            // `<!DOCTYPE na\0me><p>x</p>` → EMPTY).
            while !self.at_end() && self.cur_byte() != Some(b'>') {
                self.skip_byte();
            }
        }
        if self.cur_byte() == Some(b'>') {
            self.next();
        }

        self.raw_ranges.push((start, self.pos));
        self.sax_internal_subset(name, public_id, system_id);
    }

    /// `htmlParseExternalID` (HTMLparser.c:3293) — `SYSTEM <literal>` or
    /// `PUBLIC <pubid> [<systemid>]`, matched on the six letters through
    /// `toupper` at the cursor. Returns `(system_id, public_id)`; anything else
    /// (a `[`, a `>`, the end of the input) yields `(None, None)` and NO error —
    /// the caller then reports DOCTYPE_NOT_FINISHED.
    ///
    /// A missing blank after the keyword raises SPACE_REQUIRED but does not stop
    /// the parse (probe e7.html: `SYSTEM"x"` still gives its URI). A `PUBLIC`
    /// whose SystemLiteral is absent is FINE (:3326 only parses it when the
    /// cursor is a quote — probe e5.html); when present but unquoted its NULL is
    /// NOT an error either.
    pub(super) fn parse_external_id(&mut self) -> (Option<String>, Option<String>) {
        if self.keyword_at(0, b"SYSTEM") {
            self.pos += 6;
            self.blank_after_keyword("SYSTEM");
            self.skip_blanks();
            let uri = self.parse_system_literal();
            if uri.is_none() {
                let msg = "htmlParseExternalID: SYSTEM, no URI";
                self.error(code::URI_REQUIRED, msg);
            }
            return (uri, None);
        }
        if self.keyword_at(0, b"PUBLIC") {
            self.pos += 6;
            self.blank_after_keyword("PUBLIC");
            self.skip_blanks();
            let public = self.parse_pubid_literal();
            if public.is_none() {
                let msg = "htmlParseExternalID: PUBLIC, no Public Identifier";
                self.error(code::PUBID_REQUIRED, msg);
            }
            self.skip_blanks();
            // No error when the SystemLiteral fails: the C does not check it.
            let uri = match self.cur_byte() {
                Some(b'"') | Some(b'\'') => self.parse_system_literal(),
                _ => None,
            };
            return (uri, public);
        }
        (None, None)
    }

    /// `if (!IS_BLANK_CH(CUR)) htmlParseErr(SPACE_REQUIRED)` (:3300/:3314). At
    /// the end of the input the C reads the NUL terminator, which is not a blank,
    /// so `None` raises the error too (as in [`HtmlCtx::parse_pi`]).
    pub(super) fn blank_after_keyword(&mut self, keyword: &str) {
        if !self.cur_byte().is_some_and(is_blank_ch) {
            let msg = format!("Space required after '{keyword}'");
            self.error(code::SPACE_REQUIRED, msg);
        }
    }

    /// `htmlParseSystemLiteral` (HTMLparser.c:2981) — `'"' [^"]* '"'` or
    /// `"'" [^']* "'"`, read BYTE by byte.
    ///
    /// The C's `if (CUR_PTR < BASE_PTR) return(ret);` (:2995) is dead — the
    /// cursor never moves backwards. An invalid char (IS_CHAR_CH) records
    /// INVALID_CHAR and makes the WHOLE literal NULL, even though the cursor
    /// still ends up past the closing quote (probe e1.html: `SYSTEM "a\x01b"` →
    /// "no URI", and the `<p>` after it parses normally). An unterminated
    /// literal raises LITERAL_NOT_FINISHED and consumes everything (probe e3.html
    /// → the document ends up EMPTY).
    pub(super) fn parse_system_literal(&mut self) -> Option<String> {
        self.parse_quoted_literal("SystemLiteral", is_char_byte)
    }

    /// `htmlParsePubidLiteral` (HTMLparser.c:3033) — the same shape with
    /// [`is_pubid_byte`] instead of IS_CHAR. Its comment about `Name ::= ...`
    /// (:3047-3049) is stale: the loop is the quoted scan, nothing else.
    pub(super) fn parse_pubid_literal(&mut self) -> Option<String> {
        self.parse_quoted_literal("PubidLiteral", is_pubid_byte)
    }

    /// The body both literals share: the opening quote, then bytes until the
    /// SAME quote or the end of the input. `valid` decides per byte whether the
    /// literal survives; on failure the return is `None` while the cursor still
    /// ends past the closing quote (`len` in the C counts the bytes the same way).
    ///
    /// A MIDDLE NUL byte ends the scan WITHOUT being consumed (the C's loop is `while ((CUR != 0)
    /// && (CUR != quote))`, :2999/:3054): the closing-quote check then fails →
    /// LITERAL_NOT_FINISHED, the literal is NULL and the cursor stays ON the NUL, so everything
    /// after it is dropped by the content loop's fifth case (probed: `<!DOCTYPE html SYSTEM
    /// "a\0b"><p>x</p>` → EMPTY).
    pub(super) fn parse_quoted_literal(
        &mut self,
        kind: &str,
        valid: fn(u8) -> bool,
    ) -> Option<String> {
        let quote = match self.cur_byte() {
            Some(q @ (b'"' | b'\'')) => q,
            _ => {
                let msg = format!("{kind} \" or ' expected");
                self.error(code::LITERAL_NOT_STARTED, msg);
                return None;
            }
        };
        self.next();
        let start = self.pos;
        let mut err = false;
        loop {
            match self.cur_byte() {
                None => break,
                Some(0) => break, // CUR == 0 — a middle NUL ends the scan
                Some(c) if c == quote => break,
                Some(c) => {
                    // A character of a Latin-1 text stands for one byte of the input.
                    let char = self.input[self.pos..].chars().next().unwrap_or('\0');
                    // A marked byte is two characters here.
                    let mark = (char == crate::serialize::MARKER_PREFIX)
                        .then(|| self.input[self.pos..].chars().nth(1))
                        .flatten();
                    let size = char.len_utf8() + mark.map_or(0, char::len_utf8);
                    let c = match u8::try_from(mark.unwrap_or(char)) {
                        Ok(byte) if mark.is_some() => byte,
                        Ok(byte)
                            if self.pos < self.source.latin1_until
                                || self.source.turns().not_utf8 == Some(self.pos) =>
                        {
                            byte
                        }
                        _ => c,
                    };
                    if !valid(c) {
                        // The literal is dropped.
                        self.error_char(&format!("Invalid char in {kind}"), u32::from(c));
                        err = true;
                    }
                    self.skip_byte();
                    if self.whole.is_none() {
                        self.pos += size - 1;
                    }
                }
            }
        }
        if self.cur_byte() != Some(quote) {
            self.error(code::LITERAL_NOT_FINISHED, format!("Unfinished {kind}"));
            return None;
        }
        let end = self.pos;
        self.next();
        if err {
            return None;
        }
        // Every byte is a byte of a `String`, so the range is a char boundary;
        // `get` keeps a pathological position from panicking.
        Some(self.input.get(start..end).unwrap_or("").to_string())
    }

    /// The tree side of `xmlSAX2InternalSubset` (SAX2.c:328).
    ///
    /// `ctxt->myDoc` is never NULL here, and for HTML `ctxt->html` is always at
    /// least 1, so when an intSubset ALREADY exists the C RETURNS (:344-345)
    /// instead of replacing it: the FIRST doctype wins and a misplaced second one
    /// is dropped (probe d8.html — same tree either way, but the identifiers are
    /// not updated). `disableSAX` (the depth halt) skips the call entirely.
    pub(super) fn sax_internal_subset(
        &mut self,
        name: Option<String>,
        public_id: Option<String>,
        system_id: Option<String>,
    ) {
        if self.halted || self.disable_sax || self.int_subset.is_some() {
            return;
        }
        self.int_subset = Some(DocType {
            name,
            public_id,
            system_id,
        });
    }
}

impl HtmlCtx {
    /// `htmlParseScript` (2.11.9 HTMLparser.c:3098) — the raw text of a
    /// `<script>` / `<style>` element.
    ///
    /// The content goes to `ctxt->sax->cdataBlock`, which the HTML default handler sets to
    /// `xmlSAX2CDataBlock` (SAX2.c:2987 → :2829 → xmlSAX2Text(..., XML_CDATA_SECTION_NODE) →
    /// xmlNewCDataBlock): a CDATA SECTION node, NEVER escaped. Probed (identity, `--html`) →
    /// `<script>if (a < b) { }</script>` comes back RAW; `s15.html` keeps `<![CDATA[b]]>` as
    /// literal text.
    ///
    /// The run ends at `</` followed by a LETTER (the C's non-recovery rule,
    /// :3126-3130) — so `<script><p>x</p></script>` swallows the element
    /// (probe s7.html) and `<script>a</ b>c</script>` swallows the `</ b>` too
    /// (s2.html, s14.html). An EMPTY body emits NO node (`nbchar != 0` guard,
    /// :3160 — probe s12.html: `<style></style>` → no text child).
    ///
    /// The 1000-byte chunking (:3141-3153) is kept but is NOT observable here:
    /// unlike [`Self::parse_char_data`] there is no `areBlanks` decision per
    /// chunk, and consecutive chunks coalesce into one CDATA node (probe
    /// s9.html: 1005 chars → ONE node; s13.html: "x" + "y" split by a stray
    /// `</style>` → ONE node "xy").
    pub fn parse_script(&mut self) {
        let mut buf = String::new();
        // `nbchar` counts the COPIED bytes only (:3135-3142), so a
        // [`raw_marker_keep`](crate::serialize::raw_marker_keep) pair — the byte
        // the IS_CHAR gate never copies — keeps out of the flush block, exactly as
        // in [`Self::parse_char_data_internal`].
        let mut copied = 0usize;
        let mut pair_head = false;
        // `while (cur != 0)` (:3104) — and a NUL byte before the REAL end comes
        // back as ' ' from cur_char (htmlCurrentChar :429), so it is COPIED:
        // probe nul/n2.html `<script>a\0b</script>` → the node is "a b".
        while let Some(c) = self.cur_char() {
            if c == '<' && self.nxt(1) == Some(b'/') {
                if self.recovery() {
                    // ctxt->recovery (htmlCtxtUseOptions :6881): break only on a
                    // close tag that MATCHES the element, else record the fatal
                    // "Element %s embeds close tag" and treat `</` as text.
                    if self.close_tag_matches() {
                        break;
                    }
                    let name = self.name().unwrap_or_default().to_owned();
                    let msg = format!("Element {name} embeds close tag");
                    self.error_named(code::TAG_NAME_MISMATCH, msg, &name);
                } else if self.nxt(2).is_some_and(is_ascii_letter) {
                    break;
                }
            }
            if is_char(u32::from(c)) {
                if let Some(char) = self.no_char_here(c) {
                    self.error_char("Invalid char in CDATA", char);
                }
                buf.push(c);
            } else {
                // XML_ERR_INVALID_CHAR "Invalid char in CDATA 0x%X" — dropped.
                self.error_char("Invalid char in CDATA", c as u32);
            }
            self.pos += c.len_utf8();
            if is_char(u32::from(c)) {
                if pair_head {
                    pair_head = false;
                } else if c == crate::serialize::KEEP_PREFIX && self.pair_byte_at_cursor() {
                    pair_head = true;
                } else {
                    copied += c.len_utf8();
                }
            }
            if copied >= BIG_BUFFER_SIZE {
                // The C's mid-loop flush (:3143-3152) has NO disableSAX guard.
                self.flush_cdata(&buf);
                buf.clear();
                copied = 0;
                self.shrink();
            }
        }
        if self.halted {
            // `if (ctxt->instate == XML_PARSER_EOF) return;` (:3158) — what was still being read is
            // lost.
            return;
        }
        // The C's final flush (:3160-3168) IS guarded by `!ctxt->disableSAX`,
        // while the mid-loop 1000-char block (:3141-3152) is NOT.
        if !buf.is_empty() && !self.disable_sax {
            self.flush_cdata(&buf);
        }
    }
}

impl HtmlCtx {
    /// One buffered chunk to the tree — the tree side of `xmlSAX2CDataBlock` →
    /// `xmlSAX2Text` with XML_CDATA_SECTION_NODE (SAX2.c:2533/2829): coalesce
    /// with a TRAILING CDATA child, else create one. `ctxt->node == NULL`
    /// drops it (xmlSAX2Text :2549). The SAME XML_MAX_TEXT_LENGTH gate applies
    /// (`xmlSAX2Text` is one function for both types, :2610) —
    /// [`Self::huge_text`] with `cdata = true`.
    pub(super) fn flush_cdata(&mut self, buf: &str) {
        let buf = drop_keep(buf);
        if buf.is_empty() {
            // The C's `nbchar != 0` guard (:3160): nothing else to emit.
            return;
        }
        let node = match self.cur() {
            Some(n) => n,
            None => return,
        };
        if self.huge_text(node, buf.len(), true) {
            return;
        }
        // Parsed input CDATA — never a dict pointer.
        //
        // NOT stamped. `xmlSAX2Text`'s CDATA arm builds the node
        // with `xmlNewCDataBlock` (SAX2.c:2570/2649), which never reads
        // `ctxt->input->line` — only `xmlSAX2TextNode` (:1924-1934) does — so a
        // script/style body keeps `line == 0` and `xmlGetLineNo` falls it
        // through to its relatives (tree.c:4775-4783; the runtime does that walk
        // in `saxon_line_number`). Probed `target/probe-m34c2ay` p6/p7/p11: a
        // script whose body ends on line 2 answers 1, one whose body ends on
        // line 5 answers 3 — the SCRIPT element's line both times.
        self.doc.push_text_result(node, &buf, false, true, false);
    }
}
