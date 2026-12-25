//! Start and end tags, attributes, and the elements HTML closes or adds by itself (HTMLparser.c).

use super::*;

const BLANKS: [char; 4] = [' ', '\t', '\n', '\r'];

impl HtmlCtx {
    fn tag_mismatch(&mut self, ending: &str, open: &str) {
        let msg = format!("Opening and ending tag mismatch: {ending} and {open}");
        let mut error = HtmlError::new(code::TAG_NAME_MISMATCH, self.pos, msg);
        error.names = [Some(ending.to_owned()), Some(open.to_owned())];
        self.record(error);
    }

    /// Skip up to a `>`, which stays. A byte that is no character ends the text of the document here too
    /// (`xmlNextChar`, parserInternals.c:132-152).
    fn skip_to_tag_end(&mut self) {
        let start = self.pos;
        while !self.at_end() && self.cur_byte() != Some(b'>') {
            self.skip_byte();
        }
        self.raw_ranges.push((start, self.pos));
    }

    fn misplaced_tag(&mut self, name: &str) {
        let msg = format!("htmlParseStartTag: misplaced <{name}> tag");
        self.error_named(code::STRUCTURE_ERROR, msg, name);
    }

    /// The tree side of `xmlSAX2StartElement` (SAX2.c:1602-1706) + `nodePush`.
    ///
    /// HTML NEVER namespace-splits: `ctxt->html` is always >= 1, so the C
    /// takes the `if (ctxt->html)` branch — the name is used verbatim and the
    /// node carries no namespace (attributes ride verbatim too, `xmlns`
    /// included — SAX2.c:1766-1770).
    ///
    /// Attachment mirrors the C exactly (:1656-1706):
    /// * document empty → the element goes under the root;
    /// * an element open (`parent != NULL`) → appended under it;
    /// * NO element open but the document has children → `parent = the FIRST child`: an element
    ///   parent takes the new element as a CHILD (probed: `<html>a</html><p>b</p>` nests html#2
    ///   INSIDE html#1); a comment/PI parent goes through `xmlAddSibling`, which walks to the LAST
    ///   sibling first (tree.c:3279-3286) → the element is APPENDED at the end of the document
    ///   (probed: `<!-- c --><!-- d --><p>x</p>` → `<!-- c --><!-- d --><html>`, the element AFTER
    ///   both comments).
    ///
    /// `None` when the depth limit halts the parser (nodePush, parser.c:1778):
    /// the element is refused (the C creates it, attaches it in the
    /// doc-empty case only, then unlinks+freed it — net: not in the tree) and
    /// `halted` is set. The NAME stack is untouched, mirroring the C's
    /// post-halt divergence (htmlnamePush already ran; parsing stops at the
    /// next content-loop check).
    pub fn tree_start(&mut self, name: &str) -> Option<NodeId> {
        if self.nodes.len() > PARSER_MAX_DEPTH && !HUGE.get() {
            // xmlHaltParser: instate = EOF, disableSAX = 1.
            let msg = "Excessive depth in document: 256 use XML_PARSE_HUGE option";
            self.stop(code::INTERNAL_ERROR, msg);
            return None;
        }
        let root = self.doc.root();
        let doc_empty = self.doc.children(root).is_empty();
        // `parent = ctxt->node`, with the doc->children == NULL / parent == NULL
        // rules of SAX2.c:1656-1661.
        let parent = match self.cur() {
            Some(c) => Some(c),
            None if doc_empty => None, // xmlAddChild(doc, ret) below
            // A DOCTYPE, wherever it stands, is the first child (tree.c, `xmlCreateIntSubset`), and
            // the element becomes a sibling of it.
            None if self.int_subset.is_some() => None,
            None => Some(self.doc.children(root)[0]), // parent = doc->children
        };
        let id = match parent {
            // An element is open, or the first child IS an element:
            // xmlAddChild(parent, ret) → nested under it.
            Some(p) if self.doc.get(p).kind == NodeKind::Element => self.doc.new_element(p, name),
            // The document was empty (xmlAddChild(doc, ret)) or the first child is a comment/PI
            // (xmlAddSibling): tree.c:3279-3286 walks `cur` to its LAST sibling before inserting,
            // and that sibling chain is the document's own children — so the element is APPENDED AT
            // THE END, not right after the first child. Probed (`<!-- c --><!-- d --><p>x</p>` →
            // `<!-- c --><!-- d --><html>`).
            _ => self.doc.new_element(root, name),
        };
        // `xmlSAX2StartElement` stamps `ret->line` from
        // `ctxt->input->line` (SAX2.c:1666-1672). The cursor is wherever the C
        // fires the callback from: the END of the start tag for a real tag
        // (htmlParseStartTag :4130, on the `>`), and right after the element
        // NAME for an element htmlCheckImplied generates (:1638, called from
        // :4004 before the attributes) — so an implied skeleton element answers
        // the line its own name ends on, not the line the tag it belongs to
        // finishes on.
        self.stamp(id);
        self.nodes.push(id);
        Some(id)
    }

    /// `nodePop` (parser.c:1802) via `xmlSAX2EndElement` (SAX2.c:1819) — pop
    /// the node stack; `None` when already empty (the C returns NULL there).
    pub fn tree_end(&mut self) -> Option<NodeId> {
        self.nodes.pop()
    }

    /// `htmlAutoClose` (HTMLparser.c:1554) — `newtag` is the coming start tag
    /// (None = end of the resource). While the tag on top is one of
    /// `newtag`'s registered implicit closers, close it (endElement then
    /// namePop, in that order). With `newtag == None` everything still open
    /// is closed (`htmlAutoCloseOnEnd`). The C's SECOND while loop (:1568-1575,
    /// `newtag == NULL` after the early return) is dead code and dropped.
    pub fn auto_close(&mut self, newtag: Option<&str>) {
        while let Some(nt) = newtag {
            match self.name() {
                Some(top) if is_auto_close(nt, top) => {
                    self.tree_end();
                    self.name_pop();
                }
                _ => break,
            }
        }
        if newtag.is_none() {
            self.auto_close_on_end();
        }
    }

    /// `htmlAutoCloseOnClose` (:1485) — an end tag for `newtag` implicitly
    /// closes everything above its match, but a misplaced end tag can only
    /// close elements with LOWER OR EQUAL priority: a higher-priority element
    /// before the match makes the C ignore the end tag entirely. Implicitly
    /// closing an `END_TAG_MISMATCH` (endTag == 3) element raises the fatal
    /// TAG_NAME_MISMATCH (recorded — it never rejects).
    pub fn auto_close_on_close(&mut self, newtag: &str) {
        let priority = end_priority(newtag);
        let mut found = false;
        let mut i = self.names.len();
        while i > 0 {
            i -= 1;
            let top = &self.names[i];
            if top == newtag {
                found = true;
                break;
            }
            if end_priority(top) > priority {
                return;
            }
        }
        if !found {
            return;
        }
        // `found` guarantees newtag is on the stack, so the C's loop always
        // terminates at it; the None arm (empty stack) is unreachable and just
        // ends the loop — the C would spin on a NULL name there.
        while let Some(top) = self.name().map(String::from) {
            if top == newtag {
                break;
            }
            if tables::END_TAG_MISMATCH.contains(&top.as_str()) {
                self.tag_mismatch(newtag, &top);
            }
            self.tree_end();
            self.name_pop();
        }
    }

    /// `htmlAutoCloseOnEnd` (:1528) — close every remaining open element.
    pub fn auto_close_on_end(&mut self) {
        while !self.names.is_empty() {
            self.tree_end();
            self.name_pop();
        }
    }

    /// `htmlCheckImplied` (:1638) — generate the missing html/head/body
    /// skeleton for `newtag` (a start tag about to be pushed). `htmlOmittedDefaultValue`
    /// is the constant 1 (HTMLparser.c:45; xsltproc never calls
    /// htmlSetOmittedTags), so the C's `if (!htmlOmittedDefaultValue) return;`
    /// is dead. The startElement results are ignored by the C — so is ours.
    pub fn check_implied(&mut self, newtag: &str) {
        if self.options & HTML_PARSE_NOIMPLIED != 0 {
            return;
        }
        if newtag == "html" {
            return;
        }
        if self.names.is_empty() {
            self.name_push("html");
            self.tree_start("html");
        }
        if newtag == "body" || newtag == "head" {
            return;
        }
        if self.names.len() <= 1
            && matches!(
                newtag,
                "script" | "style" | "meta" | "link" | "title" | "base"
            )
        {
            if self.html >= 3 {
                // head already seen or generated.
                return;
            }
            self.name_push("head");
            self.tree_start("head");
        } else if !matches!(newtag, "noframes" | "frame" | "frameset") {
            if self.html >= 10 {
                // body already seen or generated.
                return;
            }
            for n in self.names.iter() {
                if n == "body" || n == "head" {
                    return;
                }
            }
            self.name_push("body");
            self.tree_start("body");
        }
    }

    /// `htmlParseAttribute` (HTMLparser.c:3756) — the attribute NAME, then —
    /// when an `=` follows the blanks — its value. Advances [`Self::pos`] past
    /// whatever was consumed and records [`Self::fatal`].
    ///
    /// `None` = the FATAL XML_ERR_NAME_REQUIRED (the first char is not a name
    /// start): the C returns NULL WITHOUT consuming, so the cursor stays put.
    pub fn parse_attribute(&mut self) -> Option<Attribute> {
        let name = match self.scan_html_name() {
            Some(name) => name,
            None => {
                // XML_ERR_NAME_REQUIRED — the C raises it HERE, not at the call
                // site, and htmlParseHTMLName consumed nothing.
                self.error(code::NAME_REQUIRED, "error parsing attribute name");
                return None;
            }
        };
        self.skip_blanks();
        if self.cur_byte() != Some(b'=') {
            // No '=': the value stays NULL (a boolean attribute, or a valueless
            // one). The C leaves the cursor AFTER the skipped blanks.
            return Some(Attribute { name, value: None });
        }
        self.next();
        self.skip_blanks();
        // The C scans the value BEFORE htmlCheckMeta, against the raw buffer
        // where the `>` is intact — the unquoted scan stops at '>' or a blank
        // (:2757-2758), the quoted one only at its closing quote. The re-decode
        // ate that `>`, so an UNQUOTED value must stop at the cut instead:
        // scanning the prefix only keeps it from running into the re-decoded
        // tail (probe u08: the value stays `UTF-16LE` and the tag still fails
        // to close). A QUOTED value keeps the whole text — the C's quoted scan
        // looks for the closing quote past the `>`, unterminated or not.
        let value = self.scan_att_value(self.tag_cut);
        Some(Attribute {
            name,
            // htmlParseHTMLAttribute re-encodes every char it reads
            // (HTMLparser.c:2832-2857), so an identity road's raw byte arrives
            // here as its own code point, NOT as the raw byte a text node keeps
            // (probe8).
            value: value.map(|v| crate::serialize::markers_to_chars(&v)),
        })
    }

    /// `htmlParseStartTag` (HTMLparser.c:3957) — `<` + name + the attribute
    /// list, stopping AT the `>` (the caller, htmlParseElementInternal, consumes
    /// it). `ctxt->atts`/`maxatts` are the C's reusable buffer; a `Vec` per call
    /// is equivalent because `nbatts` restarts at 0 and the two NULL slots are
    /// rewritten every pair.
    ///
    /// ORDER MATTERS (the C's own): the name is scanned, then `htmlAutoClose`
    /// and `htmlCheckImplied` run, THEN the misplaced-html/head/body check
    /// (which only sets `discardtag` + bumps `depth`), THEN the attributes are
    /// scanned — so a DISCARDED tag still closes and implies elements and still
    /// consumes its attributes, it just never reaches `htmlnamePush` /
    /// `startElement`.
    ///
    /// A redefined attribute raises the FATAL XML_ERR_ATTRIBUTE_REDEFINED and
    /// `goto failed`: the pair is NOT added but the scan CONTINUES (the label
    /// is inside the loop, after the `failed:` SKIP_BLANKS).
    pub fn parse_start_tag(&mut self) -> StartTag {
        if self.halted {
            // `ctxt->instate == XML_PARSER_EOF` (the nodePush depth halt).
            return StartTag::Error;
        }
        if self.cur_byte() != Some(b'<') {
            return StartTag::Error;
        }
        self.next();
        self.look();
        let name = match self.scan_html_name() {
            Some(name) => name,
            None => {
                // XML_ERR_NAME_REQUIRED, then "Dump the bogus tag like browsers do" (:3988): `while
                // ((CUR != 0) && (CUR != '>') && instate != EOF) NEXT;` — up to the '>' (NOT
                // consumed), the end, OR a middle NUL (the cursor stays ON it, so the content loop
                // ends and everything after is dropped : `<\0foo>bar` → EMPTY).
                let msg = "htmlParseStartTag: invalid element name";
                self.error(code::NAME_REQUIRED, msg);
                self.skip_to_tag_end();
                return StartTag::Error;
            }
        };
        let meta = name == "meta";

        self.auto_close(Some(&name));
        self.check_implied(&name);

        let mut discardtag = false;
        if !self.names.is_empty() && name == "html" {
            // "html at any level > 0" — XML_HTML_STRUCURE_ERROR.
            self.misplaced_tag(&name);
            discardtag = true;
            self.depth += 1;
        }
        if self.names.len() != 1 && name == "head" {
            // "head at any level != 1".
            self.misplaced_tag(&name);
            discardtag = true;
            self.depth += 1;
        }
        if name == "body" {
            // "any attempt to recurse body": depth is bumped ONCE PER match.
            for _ in 0..self.names.iter().filter(|open| *open == "body").count() {
                self.misplaced_tag(&name);
                discardtag = true;
                self.depth += 1;
            }
        }

        // (S Attribute)* S?
        let mut atts: Vec<Attribute> = Vec::new();
        self.skip_blanks();
        while self.attr_loop_open() {
            self.look();
            match self.parse_attribute() {
                Some(attr) => {
                    if atts.iter().any(|a| a.name == attr.name) {
                        // `goto failed`
                        let msg = format!("Attribute {} redefined", attr.name);
                        self.error_named(code::ATTRIBUTE_REDEFINED, msg, &attr.name);
                    } else {
                        atts.push(attr);
                    }
                }
                None => {
                    // Dump the bogus attribute string up to the next blank, the
                    // '>' or the '/>' that ends the tag — or the cut, where the
                    // re-decode's `>` would have been. The
                    // C's condition (:4106) also carries `CUR != 0`: a MIDDLE
                    // NUL byte ends the dump without being consumed.
                    let start = self.pos;
                    while !self.at_end()
                        && !is_blank_ch(self.cur_byte().expect("checked above"))
                        && self.cur_byte() != Some(b'>')
                        && !self.at_tag_end()
                        && !self.at_cut()
                    {
                        // Every step of the C's dump is `NEXT` =
                        // `xmlNextChar`, and landing on a byte the reader could not
                        // decode raises INVALID_CHAR → `disableSAX = 1` with NO
                        // halt: the tag still fires and the parse still runs, but
                        // every later char-data / comment / PI callback is muted.
                        self.skip_byte();
                    }
                    self.raw_ranges.push((start, self.pos));
                }
            }
            self.skip_blanks();
        }
        // The directive is SPENT by the tag whose `>` the re-decode ate: the
        // C's loop stopped there because it saw `>` (:4043), and every LATER
        // tag parses the re-decoded text normally (probe d04: the SECOND
        // `<meta>` still carries its attributes). Tags that end before the cut
        // never reach it and keep the directive for the tag that does.
        if self.at_cut() {
            self.tag_cut = None;
            if self.pos == self.input.len() {
                // Nothing behind the `<meta>` could be converted.
                self.look();
            }
        }

        if meta && !atts.is_empty() {
            self.check_meta(&atts);
        }

        if !discardtag {
            self.name_push(&name);
            // A halted nodePush (tree_start → None) makes the C's
            // xmlSAX2StartElement return BEFORE the attribute loop, so the
            // attributes are never attached.
            if let Some(id) = self.tree_start(&name) {
                for attr in &atts {
                    self.set_element_attribute(id, &attr.name, attr.value.as_deref());
                }
            }
            return StartTag::Opened;
        }
        StartTag::Discarded
    }

    /// The attribute-loop condition (HTMLparser.c:4043-4046): not the end of
    /// the input, not the `>` that ends the tag, and not the '/>' of an empty
    /// element. [`Self::tag_cut`] ends it too — the C's `>` is GONE there (the
    /// re-decode paired it with the next byte), so the loop must stop where it
    /// would have been.
    ///
    /// The C's first test is the raw `CUR != 0`, so a MIDDLE NUL byte ends the loop too (the cursor
    /// stays ON it): htmlParseElementInternal then takes the GT_REQUIRED road and the content loop
    /// ends the parse (probed: `<p\0>x</p>` → html>body>p with NO text).
    pub(super) fn attr_loop_open(&self) -> bool {
        !self.at_end() && self.cur_byte() != Some(b'>') && !self.at_tag_end() && !self.at_cut()
    }

    /// `(CUR == '/') && (NXT(1) == '>')` — the '/>' that ends the tag.
    pub(super) fn at_tag_end(&self) -> bool {
        self.cur_byte() == Some(b'/') && self.nxt(1) == Some(b'>')
    }

    /// The cursor reached [`Self::tag_cut`] — where the re-decode took over.
    /// The bogus-attribute dump stops here for the same reason the attribute
    /// loop does: the C's dump condition includes `CUR != '>'`, and the `>` IS
    /// the cut offset.
    pub(super) fn at_cut(&self) -> bool {
        self.tag_cut.is_some_and(|cut| self.pos >= cut)
    }

    /// `htmlCheckMeta` (HTMLparser.c:3909) — the `<meta>` tag's encoding
    /// request. The C calls [`encoding::meta_encoding_name`]
    /// 's walk and hands the name to `htmlCheckEncodingDirect`, which SWITCHES
    /// the decoding of the resource FROM THE CURSOR on (:3851-3866 re-decodes
    /// the buffer at `input->cur`). That cannot happen inside the parse — the
    /// text is already decoded — so the request is RECORDED here
    /// ([`Self::meta_event`]) and [`html_parse_bytes`] applies it.
    ///
    /// Only the FIRST name is kept: that call sets `ctxt->input->encoding`
    /// (:3810-3812), and `htmlCheckEncodingDirect` returns immediately when it
    /// is set (:3801), so every later `<meta>` is a no-op. A
    /// tag whose walk finds NO name records nothing and leaves `input->encoding`
    /// NULL, so a later `<meta>` can still switch.
    pub fn check_meta(&mut self, atts: &[Attribute]) {
        if self.meta_event.is_some() {
            return;
        }
        if let Some(name) = encoding::meta_encoding_name(atts) {
            self.meta_event = Some((self.pos, name.to_string()));
        }
    }

    /// The tree side of `xmlSAX2AttributeInternal` (SAX2.c:1094) for HTML:
    /// the name rides VERBATIM (no namespace split — `ctxt->html` is never 0,
    /// so `xmlns:` declarations stay plain attributes), and a valueless
    /// BOOLEAN attribute takes its own NAME as the value (:1138-1143,
    /// `htmlIsBooleanAttr` — the 13 names of HTMLtree.c:305).
    ///
    /// The normalization step (:1155, `xmlValidCtxtNormalizeAttributeValue`) is
    /// a NO-OP for HTML: it returns NULL unless the DTD declares the attribute
    /// with a non-CDATA type, and while the document is being parsed
    /// `doc->intSubset` is either NULL or — at the very END of
    /// htmlParseDocument (:5045-5050) — the bare default "html" subset with no
    /// declarations at all. So no attribute value is ever normalized. Only a
    /// DOCTYPE internal subset carrying ATTLIST declarations
    /// could change that.
    ///
    /// `None` → an attribute node with NO text child (SAX2.c:1352-1357 creates
    /// one only when `value != NULL`); the HTML serializer dumps it as a bare
    /// name (HTMLtree.c:687).
    pub(super) fn set_element_attribute(&mut self, elem: NodeId, name: &str, value: Option<&str>) {
        let value = match value {
            None if html_is_boolean_attr(name) => Some(name.to_string()),
            other => other.map(str::to_string),
        };
        let attr = self.doc.set_attribute_opt(elem, name, value.as_deref());
        // The attribute lands while `xmlSAX2StartElement` is still
        // running (htmlParseStartTag :4130 hands the whole atts array over, and
        // the cursor is on the `>`), so it answers the same line the element
        // does. libxml2's own attribute node carries no `line` (only the element
        // is stamped at SAX2.c:1666), so `xmlGetLineNo` falls an attribute
        // through to its PARENT (tree.c:4781-4783) — the same number (probed
        // p3: `class`/`id` over a three-line start tag both answer 5).
        self.stamp(attr);
        self.register_html_id(elem, attr, name, value.as_deref());
    }

    /// The ID registration of `xmlSAX2AttributeInternal` (2.11.9 SAX2.c:
    /// 1403-1431) on an HTML document. The XML reader's
    /// equivalent is `parser.rs`'s `register_id_ref`, but the two answer
    /// through DIFFERENT rules: here `doc->type` is
    /// `XML_HTML_DOCUMENT_NODE`, which `xmlIsID` handles in its own branch.
    ///
    /// THE GATE (SAX2.c:1403-1409): the attribute must carry exactly one TEXT
    /// child. A valueless non-boolean attribute has none (probe a06:
    /// `<div id>` → `id('foo')` finds nothing, and the tree keeps the bare
    /// name); an empty value DOES reach `xmlAddID`, which refuses it there
    /// (`value[0] == 0`, valid.c:2676) — probe a05/b14.
    ///
    /// WHAT COUNTS AS AN ID (probed: 38 shapes):
    /// * `xml:id` — a BYTE compare on the stored name, taken BEFORE `xmlIsID`
    ///   (SAX2.c:1415). The value is registered UNCONDITIONALLY: a non-NCName
    ///   one only raises the non-fatal `XML_DTD_XMLID_VALUE` warning on stderr
    ///   (b03 `xml:id="1abc"` → found, b04 `xml:id="a:b"` → found, a11
    ///   `xml:id="foo bar"` → warned, not found because `id()` tokenizes).
    /// * otherwise `xmlIsID(doc, ctxt->node, ret)`'s HTML branch
    ///   (valid.c:2780-2785): the stored name is `id` on ANY element
    ///   (a01/b08/b11/b15/b16), or `name` on an element whose stored name is
    ///   `a` (a03/b07/b12/b18; `<p name>`/`<span name>` do NOT — a04/a12).
    ///   `attr->ns` is always NULL here (HTML never namespace-splits), so the
    ///   `xml`-prefix check above that branch never fires (a20 `x:id` → no).
    /// * `xmlIsRef` answers 0 for an HTML document (valid.c:3128-3131, its
    ///   body is `/* TODO @@@ */`), so NOTHING is ever registered as a ref.
    ///
    /// The DTD is NEVER consulted: the HTML branch returns before
    /// `xmlGetDtdAttrDesc`, so an `ATTLIST ... ID`/`IDREF` declaration in the
    /// internal subset registers nothing (b05/b06).
    ///
    /// A duplicate value keeps the FIRST registration and warns on stderr
    /// (a07/a18/b10 — `xmlHashAddEntry` fails, valid.c:2722-2733);
    /// [`Document::add_id`] already models that.
    pub(super) fn register_html_id(
        &mut self,
        elem: NodeId,
        attr: NodeId,
        name: &str,
        value: Option<&str>,
    ) {
        // No value → no text child → the SAX2.c gate refuses the registration.
        let Some(content) = value else {
            return;
        };
        let is_id =
            name == "xml:id" || name == "id" || (name == "name" && self.doc.get(elem).name == "a");
        if name == "xml:id" && !crate::templates::validate_ncname(content.trim_matches(BLANKS)) {
            let msg = format!("xml:id : attribute value {content} is not an NCName");
            self.error_id(code::XMLID_VALUE, msg, content, None);
        }
        if is_id && !self.doc.add_id(content, attr) && !content.is_empty() {
            let element = self.doc.get(elem).name.clone();
            let msg = format!("ID {content} already defined");
            self.error_id(code::ID_REDEFINED, msg, content, Some(&element));
        }
    }

    // ---- End tag + element ---------------------------------

    /// `htmlParseEndTag` (2.11.9 HTMLparser.c:4162) — `</name ...>`. Returns
    /// the C's `ret`: `true` ONLY when the top of the name stack popped (the
    /// content loop, b-vii, uses it to refresh its "current node"
    /// bookkeeping). NOTE: 2.11.9's end tag has NO attribute-skipping loop
    /// and no HTML5 branch (2.16's does — `third_party/libxml2` differs).
    ///
    /// The C order: the `</` check (LTSLASH_REQUIRED — defensive, the content
    /// loop tests first), the name scan — a NULL name is SILENT (probe
    /// `bogus.html`: `</0>` raises NO error and leaves the cursor after
    /// `</`), blanks + the `>` (GT_REQUIRED skips to the next one and then
    /// consumes it), the misplaced-html/body/head depth-counter rule, the
    /// stack search (unexpected end tag → TAG_NAME_MISMATCH),
    /// `htmlAutoCloseOnClose`, the opening/ending mismatch check (RECORDED —
    /// it does NOT stop the function), and the pop.
    pub fn parse_end_tag(&mut self) -> bool {
        if self.cur_byte() != Some(b'<') || self.nxt(1) != Some(b'/') {
            // XML_ERR_LTSLASH_REQUIRED "htmlParseEndTag: '</' not found".
            self.error(code::LTSLASH_REQUIRED, "htmlParseEndTag: '</' not found");
            return false;
        }
        self.pos += 2; // SKIP(2)
        let name = match self.scan_html_name() {
            Some(name) => name,
            // htmlParseHTMLName NULL: the C returns 0 WITHOUT an error —
            // '</' stays consumed and the rest becomes text (b-iv).
            None => return false,
        };
        self.skip_blanks();
        if self.cur_byte() != Some(b'>') {
            // XML_ERR_GT_REQUIRED "End tag : expected '>'" — skip to the next '>' (NOT consumed
            // here; the check below consumes it). Probe `attrs.html`: `</p foo>` still pops p. The
            // C's skip (:4186) is `while ((CUR != 0) && (CUR != '>')) NEXT;`: a MIDDLE NUL byte
            // ends it WITHOUT being consumed, so the `>` is never reached and everything after the
            // NUL is dropped by the content loop (probed: `<div><p>x</p\0>tail</div>` → the text
            // "tail" never lands).
            self.error(code::GT_REQUIRED, "End tag : expected '>'");
            self.skip_to_tag_end();
        }
        if self.cur_byte() == Some(b'>') {
            self.next();
        }
        // "if we ignored misplaced tags in htmlParseStartTag don't pop them
        // out now": the depth counter absorbs the end tag instead. Probe
        // `depth.html`: `<div><html></html>`.
        if self.depth > 0 && matches!(name.as_str(), "html" | "body" | "head") {
            self.depth -= 1;
            return false;
        }
        // The name must be on the stack — else it's "just an error".
        if !self.names.iter().any(|n| n == &name) {
            let msg = format!("Unexpected end tag : {name}");
            self.error_named(code::TAG_NAME_MISMATCH, msg, &name);
            return false;
        }
        self.auto_close_on_close(&name);
        // Well formedness: opening and ending must match — the error is
        // RECORDED and the function falls through to the pop check. The
        // C's `ctxt->name != NULL` guard always holds here: the name was
        // found on the stack and htmlAutoCloseOnClose stops AT it (or is
        // blocked above it — probe `block.html`).
        if let Some(top) = self.names.last().filter(|top| **top != name).cloned() {
            self.tag_mismatch(&name, &top);
        }
        if self.name() == Some(name.as_str()) {
            self.tree_end(); // sax->endElement → nodePop
            self.name_pop(); // htmlnamePop (htmlNodeInfoPop is a no-op)
            true
        } else {
            false
        }
    }

    /// `htmlParseElementInternal` (2.11.9 HTMLparser.c:4648) — the start tag
    /// (b-ii) plus what follows it: the '/>' empty-element form, the '>' or
    /// the GT-required error path, and the DTD empty-element close. The C is
    /// void; the record_info bookkeeping is unobservable (xsltproc never
    /// enables HTML_PARSE_RECORD_INFO).
    ///
    /// A DISCARDED tag (failed == 1) does NOT return early — `name` is the
    /// TOP of the pre-existing stack (htmlnamePush never ran), so the '/>'
    /// and the DTD-empty checks act on the WRONG element. Probe
    /// `dischar.html`: `<div><head/>` closes div, and the later `</div>`
    /// is "unexpected".
    pub fn parse_element_internal(&mut self) {
        if self.halted {
            // instate == XML_PARSER_EOF (the nodePush depth halt).
            return;
        }
        let failed = self.parse_start_tag();
        let name = self.name().map(str::to_string);
        // (failed == -1) || (name == NULL) — the C reads ctxt->name even on
        // failure; both cases just eat a '>' and return.
        if failed == StartTag::Error || name.is_none() {
            if self.cur_byte() == Some(b'>') {
                self.next();
            }
            return;
        }
        let name = name.expect("checked above");
        // Unknown tag: XML_HTML_UNKNOWN_TAG "Tag %s invalid" — RECORDED, the
        // element is STILL opened (probe `unknown.html`: exit 0).
        if !html_tag_known(&name) {
            let msg = format!("Tag {name} invalid");
            self.error_named(code::UNKNOWN_TAG, msg, &name);
        }
        // Empty Element labeled the XML/SGML way: '<name/>' — closes whatever
        // `name` refers to (the quirk above for a discarded tag). Probe
        // `emptytag.html`: `<p a="1"/>` (p is NOT DTD-empty).
        if self.cur_byte() == Some(b'/') && self.nxt(1) == Some(b'>') {
            self.pos += 2; // SKIP(2)
            self.tree_end(); // endElement(name) → nodePop
            self.name_pop();
            return;
        }
        if self.cur_byte() == Some(b'>') {
            self.next();
        } else {
            // XML_ERR_GT_REQUIRED "Couldn't find end of Start Tag %s" —
            // probe `gt.html`: `<p` at EOF. The pop check always holds (name
            // was read from ctxt->name; nothing changed the stack in between).
            let msg = format!("Couldn't find end of Start Tag {name}");
            self.error_named(code::GT_REQUIRED, msg, &name);
            if self.name() == Some(name.as_str()) {
                self.tree_end(); // nodePop
                self.name_pop();
            }
            self.finish_element_parsing();
            return;
        }
        // Empty Element from the DTD definition (html40ElementTable's empty).
        if html_tag_is_empty(&name) {
            self.tree_end();
            self.name_pop();
        }
        // record_info push — unobservable.
    }

    /// `htmlParserFinishElementParsing` (2.11.9 HTMLparser.c:4619) — the
    /// record_info bookkeeping is unobservable, so only the CUR==0 auto-close
    /// remains: at the end of the input, everything still open is closed.
    pub fn finish_element_parsing(&mut self) {
        if self.at_end() {
            // CUR == 0 — the C reads the buffer's NUL terminator at the end, and
            // a literal NUL byte in the input is indistinguishable from it.
            self.auto_close_on_end();
        }
    }

    // ---- Text + references ----------------------------------

    /// `htmlCheckParagraph` (2.11.9 HTMLparser.c:1706) — imply a `p` around
    /// character data when the element the text would land in cannot hold it.
    /// Returns the C's 1/0 (its -1 is the unreachable `ctxt == NULL`).
    ///
    /// The rule: with NOTHING open (`ctxt->name == NULL`) or with the open tag one of
    /// [`tables::NO_CONTENT_ELEMENTS`] (html, head), a `p` is opened: `htmlAutoClose(Some("p"))`
    /// first — which closes an open `head` ({"head", "p"} is in START_CLOSE), then
    /// `htmlCheckImplied("p")`, then the name push and the startElement. Probed (`<head>x</head>`):
    /// head is closed, body is implied, the text lands in a `p` under it. The C's
    /// `htmlOmittedDefaultValue` guard is dead (the constant 1 — see [`Self::check_implied`]).
    pub fn check_paragraph(&mut self) -> bool {
        let inserts = match self.name() {
            None => true,
            Some(tag) => tables::NO_CONTENT_ELEMENTS.contains(&tag),
        };
        if !inserts {
            return false;
        }
        self.auto_close(Some("p"));
        self.check_implied("p");
        self.name_push("p");
        // The C ignores startElement's result; a halted nodePush leaves the name
        // pushed but the node refused (tree_start documents that divergence).
        self.tree_start("p");
        true
    }
}

impl HtmlCtx {
    /// The recovery branch's match (:3116-3120): `xmlStrncasecmp(ctxt->name,
    /// cur + 2, strlen(ctxt->name)) == 0` — the element's own name against the
    /// bytes after the `</`, case-insensitively. When the input runs out the C
    /// compares against the buffer's NUL terminator, which never matches.
    pub(super) fn close_tag_matches(&self) -> bool {
        let name = match self.name() {
            Some(n) => n,
            None => return false,
        };
        let bytes = self.input.as_bytes();
        let start = self.pos + 2;
        if start + name.len() > bytes.len() {
            return false;
        }
        bytes[start..start + name.len()]
            .iter()
            .zip(name.bytes())
            .all(|(a, b)| a.eq_ignore_ascii_case(&b))
    }
}
