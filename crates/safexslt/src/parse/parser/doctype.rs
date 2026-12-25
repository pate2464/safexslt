//! The document type declaration: internal and external subset, element, attribute and notation declarations (libxml2 parser.c).

use super::*;
use crate::parse::subset::Doctype;

const NOT_FINISHED: &str = "DOCTYPE improperly terminated";
const CONTENT_BOUNDARY: &str = "Element content declaration doesn't start and stop";

impl Parser {
    /// DOCTYPE: `<!DOCTYPE` S Name (ExternalID)? (S? '[' internal ']'| '>').
    /// The external identifier is parsed with libxml2's well-formedness rules
    /// (xmlParseExternalID, parser.c:4792) but the external subset is not loaded
    /// yet. The internal subset is fully parsed into [`Dtd`].
    pub(super) fn parse_doctype(&mut self) -> Result<(), Error> {
        for _ in 0..9 {
            self.bump(); // '<!DOCTYPE'
        }
        // parser.c:8283: libxml2 doesn't insist on a blank here.
        self.skip_blanks_pe()?;
        let name = self.parse_name_looking()?;
        self.prolog.doctype = Some(Doctype {
            name: name.clone(),
            before: self.doc.children(self.doc.root()).len(),
            ..Doctype::default()
        });
        if name.is_none() {
            let msg = "xmlParseDocTypeDecl : no DOCTYPE name !".to_string();
            self.carry_on("NAME_REQUIRED", msg)?;
        }
        self.skip_blanks_pe()?;
        let (public, uri) = self.parse_external_id(true)?;
        if public.is_some() || uri.is_some() {
            self.dtd.has_external_subset = true;
        }
        // parser.c:8311-8313 calls `sax->internalSubset` for EVERY
        // DOCTYPE, before the `[...]` body is parsed, and SAX2.c:350-351 creates
        // the subset with the RAW literals — so `doc->intSubset` exists even for
        // `<!DOCTYPE res>` with no body, and its ids are the literals as written.
        self.doc.has_int_subset = true;
        self.doc.int_ids = (public.clone(), uri.clone());
        // parser.c:8006-8007: ctxt->extSubURI/extSubSystem — the external
        // subset loader gates on the system id (SAX2.c:277): a PUBLIC-only
        // DOCTYPE is never loaded.
        if let Some(uri) = uri {
            self.ext_id = Some((public, uri));
        }
        self.skip_blanks_pe()?;
        if self.peek() == Some('[') {
            // '[' intSubset ']' S? '>' — the closing '>' is required (XML 1.0
            // DocTypeDecl).
            self.next()?;
            self.in_dtd = true;
            self.parse_internal_subset()?;
            self.skip_blanks_pe()?;
            self.in_dtd = false;
            if self.peek() == Some('>') {
                self.next()?;
            } else {
                self.carry_on("DOCTYPE_NOT_FINISHED", NOT_FINISHED.to_string())?;
            }
        } else {
            if self.peek() != Some('>') {
                self.carry_on("DOCTYPE_NOT_FINISHED", NOT_FINISHED.to_string())?;
            }
            // parser.c:8332: whatever stands in the place of the bracket is skipped.
            self.look()?;
            if self.peek().is_some() {
                self.bump();
                // xmlNextChar has looked at what it skips, and says so behind it.
                if let Some(c) = self.input.get(self.pos - 1).copied().filter(|c| *c != '\0') {
                    self.report_char(c);
                }
            }
        }
        Ok(())
    }

    /// The warning of the loader about a file the DTD names, with the place in the document
    /// (error.c:751-783 `xmlParserWarning`). It names the public id when there is no URI, and
    /// says nothing without either (xsltproc.c:189-197).
    pub(super) fn warn_not_loaded(&mut self, uri: Option<&str>, public: Option<&str>) {
        let Some(name) = uri.or(public) else {
            return;
        };
        // libxml2 prints what the parse found before this at once.
        self.flush_ns_rows();
        let place = self.place_in_dtd(true);
        for row in crate::runtime::dtd_warning_lines(place, name, self.opts.nonet) {
            crate::stderr::line(format_args!("{row}"));
        }
    }

    /// The same for the file of an entity in the content. It is read with a context of its own
    /// that has no place yet.
    pub(super) fn warn_entity_not_loaded(&mut self, uri: Option<&str>, public: Option<&str>) {
        let rows = match (uri, public) {
            (Some(uri), _) if self.opts.nonet => crate::runtime::load_failure_lines(uri),
            (Some(uri), _) => crate::runtime::load_failure_lines_no_nonet(uri),
            (None, Some(public)) => crate::runtime::load_failure_lines_no_nonet(public),
            (None, None) => return,
        };
        self.flush_ns_rows();
        for row in rows {
            crate::stderr::line(format_args!("{row}"));
        }
    }

    // -- external subset ------------------------------------

    /// Load and parse the external subset (xmlSAX2ExternalSubset, SAX2.c:271 +
    /// xmlParseExternalSubset, parser.c:7064). Gated on a SYSTEM id — a
    /// PUBLIC-only DOCTYPE is never loaded (SAX2.c:277). Any load failure is a
    /// WARNING, not fatal (parserInternals.c:228-239). libxml2 parses the
    /// subset on a fresh input with filename = the resolved subset URI
    /// (SAX2.c:324-336); we swap the input and parse the same subset grammar
    /// in an external context, recording declarations in the same `Dtd`
    /// (internal declarations win: the entity tables are consulted
    /// internal-first, entities.c:208/428).
    pub(super) fn load_external_subset(&mut self) -> Result<(), Error> {
        let Some((public, system_id)) = self.ext_id.take() else {
            return Ok(());
        };
        // A system id that isn't a URI reference, one with a space for example, resolves to
        // nothing (`xmlBuildURI`), and then only a catalog can find the file by its public id.
        let uri = if uri_reference_is_valid(&system_id) {
            Some(resolve_uri(&system_id, self.file_uri.as_deref())?)
        } else {
            None
        };
        // `xmlSAX2ResolveEntity` (SAX2.c:533) hands the loader the PUBLIC id of the DOCTYPE, so a
        // catalog can know the file by that alone.
        let loaded = load_resource(uri.as_deref(), public.as_deref(), self.opts.nonet)?;
        let Some((opened, text)) = loaded else {
            // A warning only: the subset is left out and the transform succeeds.
            self.warn_not_loaded(uri.as_deref(), public.as_deref());
            return Ok(());
        };
        // SAX2.c:404 `xmlNewDtd(doc, name, ExternalID, SystemID)`
        // runs AFTER `resolveEntity` answered a non-NULL input (:397-402), so
        // `doc->extSubset` — and with it its RAW ids — exists only once the file
        // is really there.
        self.doc.ext_ids = Some((public, Some(system_id)));
        let old_input = std::mem::take(&mut self.input);
        let old_pos = self.pos;
        let old_stack = std::mem::take(&mut self.pe_stack);
        let old_file = self.file_uri.take();
        let old_expanded = std::mem::take(&mut self.expanded_text);
        let old_ext = self.in_ext_subset;
        // The file has its own lines.
        let old_line = (self.line_anchor, self.line_base);
        let old_outer = std::mem::take(&mut self.line_outer);
        (self.line_anchor, self.line_base) = (0, 1);
        self.input = text.chars().collect();
        self.limit = self.input.len();
        self.pos = 0;
        // xmlParseExternalSubset marks the fresh input external (parser.c:7033):
        // every SKIP_BLANKS in the subset expands parameter references
        // (expandPE, parser.c:2152) — see [`Parser::skip_blanks_pe`].
        self.in_ext_subset = true;
        // The subset's input filename is the resource that was OPENED (C:
        // xmlNewInputFromFile stamps `xmlCanonicPath(resource)`,
        // parserInternals.c:1587) — the hook's answer when the catalog resolved,
        // the `--path` CANDIDATE when the retry found it, the URI itself
        // otherwise. Entities inside the subset resolve against it,
        // so a redirected subset carries the redirected file's base.
        self.file_uri = Some(opened);
        let result = self.parse_external_subset_body();
        self.input = old_input;
        self.limit = self.input.len();
        self.pos = old_pos;
        self.pe_stack = old_stack;
        self.file_uri = old_file;
        self.expanded_text = old_expanded;
        self.in_ext_subset = old_ext;
        (self.line_anchor, self.line_base) = old_line;
        self.line_outer = old_outer;
        result
    }

    /// `xmlParseExternalSubset` (parser.c:6995-7060) over the file, whose input is in place.
    pub(super) fn parse_external_subset_body(&mut self) -> Result<(), Error> {
        if self.peek_is("<?xml") {
            self.parse_text_decl()?;
        }
        self.skip_blanks_pe()?;
        while self.peek().is_some() {
            if self.peek_is("<![") {
                self.parse_conditional_sections()?;
            } else if self.peek_is("<!") || self.peek_is("<?") {
                self.parse_markup_decl(true)?;
            } else {
                let msg = "Content error in the external subset".to_string();
                return Err(self.fail("EXT_SUBSET_NOT_FINISHED", msg));
            }
            self.skip_blanks_pe()?;
        }
        Ok(())
    }
}

impl Parser {
    /// `xmlParseConditionalSections` (parser.c:6675-6798), called at `<![`.
    pub(super) fn parse_conditional_sections(&mut self) -> Result<(), Error> {
        const MARKUP: &str = "All markup of the conditional section is not";
        let in_external = self.in_ext_subset;
        // The inputs in which the open INCLUDE sections started.
        let mut open = Vec::new();
        loop {
            if self.match_literal("<![") {
                let input = self.input_id();
                self.skip_blanks_pe()?;
                let include = self.match_literal("INCLUDE");
                if !include && !self.match_literal("IGNORE") {
                    let msg = "conditional section INCLUDE or IGNORE keyword expected";
                    return Err(self.fail("CONDSEC_INVALID_KEYWORD", msg.to_string()));
                }
                self.skip_blanks_pe()?;
                if self.peek() != Some('[') {
                    let msg = "XML conditional section '[' expected".to_string();
                    return Err(self.fail("CONDSEC_INVALID", msg));
                }
                self.same_input(input, MARKUP)?;
                self.bump();
                if include {
                    open.push(input);
                } else if self.skip_ignored() {
                    self.same_input(input, MARKUP)?;
                    self.match_literal("]]>");
                } else {
                    let msg = "XML conditional section not closed".to_string();
                    return self.carry_on("CONDSEC_NOT_FINISHED", msg);
                }
            } else if let Some(&input) = open.last().filter(|_| self.peek_is("]]>")) {
                open.pop();
                self.same_input(input, MARKUP)?;
                self.match_literal("]]>");
            } else if self.peek_is("<!") || self.peek_is("<?") {
                self.parse_markup_decl(in_external)?;
            } else {
                let msg = "Content error in the external subset".to_string();
                return Err(self.fail("EXT_SUBSET_NOT_FINISHED", msg));
            }
            if open.is_empty() {
                return Ok(());
            }
            self.skip_blanks_pe()?;
        }
    }

    /// Skip the content of an IGNORE section with the sections in it, up to its `]]>`. False when
    /// the input ends before that.
    fn skip_ignored(&mut self) -> bool {
        let mut depth = 0usize;
        while self.peek().is_some() {
            if self.match_literal("<![") {
                depth += 1;
            } else if self.peek_is("]]>") {
                if depth == 0 {
                    return true;
                }
                self.match_literal("]]>");
                depth -= 1;
            } else {
                self.bump();
            }
        }
        false
    }
}

impl Parser {
    /// ExternalID ::= 'SYSTEM' S SystemLiteral | 'PUBLIC' S PubidLiteral (S SystemLiteral)?
    /// (`xmlParseExternalID`, parser.c:4665-4713). `strict` asks for the system literal after
    /// PUBLIC; only a notation may go without. The answer is the public and the system id.
    pub(super) fn parse_external_id(
        &mut self,
        strict: bool,
    ) -> Result<(Option<String>, Option<String>), Error> {
        let mut public = None;
        if self.match_literal("SYSTEM") {
            self.required_space("Space required after 'SYSTEM'")?;
        } else if self.match_literal("PUBLIC") {
            self.required_space("Space required after 'PUBLIC'")?;
            public = self.parse_pubid_literal()?;
            if public.is_none() {
                let msg = "PUBLIC, the Public Identifier is missing".to_string();
                self.carry_on("PUBID_REQUIRED", msg)?;
            }
            if strict {
                self.required_space("Space required after the Public Identifier")?;
            } else if self.skip_blanks_pe()? == 0 || !matches!(self.peek(), Some('\'' | '"')) {
                return Ok((public, None));
            }
        } else {
            return Ok((None, None));
        }
        let system = self.parse_system_literal()?;
        if system.is_none() {
            let msg = "SYSTEM or PUBLIC, the URI is missing".to_string();
            self.carry_on("URI_REQUIRED", msg)?;
        }
        Ok((public, system))
    }

    /// Skip the blanks at the cursor. Without any the parse goes on with an error.
    pub(super) fn required_space(&mut self, msg: &str) -> Result<bool, Error> {
        if self.skip_blanks_pe()? > 0 {
            return Ok(true);
        }
        self.carry_on("SPACE_REQUIRED", msg.to_string())?;
        Ok(false)
    }

    /// SystemLiteral (`xmlParseSystemLiteral`, parser.c:4189-4252).
    fn parse_system_literal(&mut self) -> Result<Option<String>, Error> {
        self.parse_literal("SystemLiteral", |c| is_char(c as u32))
    }

    /// The text between quotes, as far as `allowed` characters go.
    fn parse_literal(
        &mut self,
        kind: &str,
        allowed: fn(char) -> bool,
    ) -> Result<Option<String>, Error> {
        let Some(quote) = self.peek().filter(|c| matches!(c, '"' | '\'')) else {
            let msg = "SystemLiteral \" or ' expected".to_string();
            self.carry_on("LITERAL_NOT_STARTED", msg)?;
            return Ok(None);
        };
        let opened = self.next();
        self.go_on(opened, ())?;
        // A public id is read byte by byte, without a look at the quote behind it.
        let bytewise = kind == "Public ID";
        // parser.c:4195-4197 and :4275-4277
        let longest = if self.opts.huge { 10_000_000 } else { 50_000 };
        let mut out = String::new();
        loop {
            if !bytewise {
                self.look()?;
            }
            let Some(c) = self.peek().filter(|c| allowed(*c) && *c != quote) else {
                break;
            };
            out.push(c);
            if out.len() > longest {
                self.long_name(kind)?;
                return Ok(None);
            }
            self.next()?;
        }
        if self.peek() == Some(quote) {
            self.bump();
        } else {
            let msg = "Unfinished System or Public ID \" or ' expected".to_string();
            self.carry_on("LITERAL_NOT_FINISHED", msg)?;
        }
        Ok(Some(out))
    }

    /// PubidLiteral (`xmlParsePubidLiteral`, parser.c:4267-4335).
    fn parse_pubid_literal(&mut self) -> Result<Option<String>, Error> {
        self.parse_literal("Public ID", is_pubid_char)
    }

    /// `xmlParseInternalSubset` (parser.c:8337-8396), called behind the `[`.
    pub(super) fn parse_internal_subset(&mut self) -> Result<(), Error> {
        self.skip_blanks_pe()?;
        while self.peek() != Some(']') || !self.pe_stack.is_empty() {
            // Conditional sections are only allowed in a file the subset refers to.
            if self.pe_stack.last().is_some_and(|f| f.external) && self.peek_is("<![") {
                self.parse_conditional_sections()?;
            } else if self.peek_is("<!") || self.peek_is("<?") {
                self.parse_markup_decl(false)?;
            } else if self.peek() == Some('%') {
                self.parse_peref()?;
            } else {
                const MSG: &str =
                    "internal error: xmlParseInternalSubset: error detected in Markup declaration";
                self.record("INT_SUBSET_NOT_FINISHED", MSG.to_string(), true);
                return Err(xml("INT_SUBSET_NOT_FINISHED"));
            }
            self.skip_blanks_pe()?;
            self.look()?;
        }
        self.next()?;
        self.skip_blanks_pe()?;
        Ok(())
    }

    /// markupdecl (`xmlParseMarkupDecl`, parser.c:6815-6859), called at `<!` or `<?`. What none of
    /// the declarations takes is left to the loop of the subset.
    fn parse_markup_decl(&mut self, in_external: bool) -> Result<(), Error> {
        self.look()?;
        if self.peek_is("<?") {
            // libxml2 hangs these into the DTD, not into the tree (SAX2.c:895).
            let (target, content) = self.parse_pi_content()?;
            let line = self.line();
            self.note_declaration(in_external, Declaration::Pi(target, content, line));
            return Ok(());
        }
        let next = (self.peek_at(2), self.peek_at(3));
        self.match_literal("<!");
        match next {
            (Some('E'), Some('L')) => self.parse_element_decl(in_external),
            (Some('E'), Some('N')) => {
                let read = self.parse_entity_decl(in_external);
                self.in_entity_decl = false;
                read
            }
            (Some('A'), _) => self.parse_attlist_decl(in_external),
            (Some('N'), _) => self.parse_notation_decl(in_external),
            (Some('-'), _) if self.match_literal("--") => {
                let text = self.scan_comment_content()?;
                let line = self.line();
                self.note_declaration(in_external, Declaration::Comment(text, line));
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

impl Parser {
    /// Keep a declaration for [`Prolog`], in the subset it stands in.
    pub(super) fn note_declaration(&mut self, in_external: bool, declaration: Declaration) {
        if let Some(doctype) = &mut self.prolog.doctype {
            if in_external {
                doctype.external.push(declaration);
            } else {
                doctype.internal.push(declaration);
            }
        }
    }

    /// elementdecl (`xmlParseElementDecl`, parser.c:6596-6673), called behind the `<!`. The engine
    /// has no use for the content model, because libxslt never validates; it is kept for [`Prolog`].
    fn parse_element_decl(&mut self, in_external: bool) -> Result<(), Error> {
        let input = self.input_id();
        if !self.match_literal("ELEMENT") {
            return Ok(());
        }
        if !self.required_space("Space required after 'ELEMENT'")? {
            return Ok(());
        }
        let Some(name) = self.parse_name_looking()? else {
            let msg = "xmlParseElementDecl: no name for Element".to_string();
            return self.carry_on("NAME_REQUIRED", msg);
        };
        self.required_space("Space required after the element name")?;
        let content = if self.match_literal("EMPTY") {
            Some(Content::Empty)
        } else if self.match_literal("ANY") {
            Some(Content::Any)
        } else if self.peek() == Some('(') {
            let group = self.input_id();
            self.next()?;
            self.skip_blanks_pe()?;
            self.look()?;
            let content = if self.match_literal("#PCDATA") {
                self.parse_mixed_content(group)?.map(Content::Mixed)
            } else {
                self.parse_children_content(group, 1)?
                    .map(Content::Children)
            };
            self.skip_blanks_pe()?;
            content
        } else if self.peek() == Some('%') && !self.in_ext_subset && self.pe_stack.is_empty() {
            let msg = "PEReference: forbidden within markup decl in internal subset".to_string();
            return self.carry_on("PEREF_IN_INT_SUBSET", msg);
        } else {
            let msg = "xmlParseElementDecl: 'EMPTY', 'ANY' or '(' expected".to_string();
            return self.carry_on("ELEMCONTENT_NOT_STARTED", msg);
        };
        self.skip_blanks_pe()?;
        if self.peek() != Some('>') {
            return self.carry_on("GT_REQUIRED", "expected '>'".to_string());
        }
        self.same_input(input, "Element declaration doesn't start and stop")?;
        self.next()?;
        let Some(content) = content.filter(|_| !self.is_broken()) else {
            return Ok(());
        };
        // valid.c:1517-1529: the first declaration of an element in a subset stays.
        let again =
            |d: &Declaration| matches!(d, Declaration::Element { name: n, .. } if *n == name);
        if self.declarations(in_external).iter().any(again) {
            let local = split_qname3(&name).0;
            let msg = format!("Redefinition of element {local}");
            let names = [Some(local.as_str()), None, None];
            self.note("validity error", "DTD_ELEM_REDEFINED", msg, names);
        }
        self.note_declaration(in_external, Declaration::Element { name, content });
        Ok(())
    }

    /// The declarations read so far of the internal or the external subset.
    fn declarations(&self, in_external: bool) -> &[Declaration] {
        match &self.prolog.doctype {
            Some(doctype) if in_external => &doctype.external,
            Some(doctype) => &doctype.internal,
            None => &[],
        }
    }

    /// What `xmlSAX2AttributeDecl` and `xmlAddAttributeDecl` say about the declaration of an
    /// attribute, before it is noted (SAX2.c:706-716, valid.c:2020-2131). `names` are those of
    /// the element and of the attribute, with and without its prefix; `refused` is a default
    /// value that doesn't fit the type.
    fn check_attribute_decl(
        &mut self,
        in_external: bool,
        names: [&str; 3],
        atype: &AttrType,
        refused: Option<&str>,
    ) {
        const ERROR: &str = "validity error";
        let [element, full, local] = names;
        let is_id = *atype == AttrType::Id;
        if full == "xml:id" && !is_id {
            let msg = "xml:id : attribute type should be ID".to_string();
            self.note(ERROR, "DTD_XMLID_TYPE", msg, [None; 3]);
        }
        if let Some(value) = refused {
            let msg = format!("Attribute {element} of {local}: invalid default value");
            let names = [Some(element), Some(local), Some(value)];
            self.note(ERROR, "DTD_ATTRIBUTE_DEFAULT", msg, names);
        }
        let key = (element.to_owned(), local.to_owned(), split_qname3(full).1);
        let declared = self.dtd.attr_decls.contains_key(&key);
        // An attribute of the internal subset hides the one here without a word.
        let is_known = |parser: &Self, external| {
            (parser.declarations(external).iter()).any(|d| {
                let Declaration::Attribute {
                    element: e,
                    name,
                    prefix,
                    ..
                } = d
                else {
                    return false;
                };
                (e, name, prefix) == (&key.0, &key.1, &key.2)
            })
        };
        if declared && in_external && is_known(self, false) {
            return;
        }
        if declared && is_known(self, in_external) {
            let msg = format!("Attribute {local} of element {element}: already defined");
            let names = [Some(local), Some(element), None];
            self.note("validity warning", "DTD_ATTRIBUTE_REDEFINED", msg, names);
            return;
        }
        let has_id = (self.declarations(in_external).iter()).any(|d| {
            matches!(d, Declaration::Attribute { element: e, atype: AttrType::Id, .. } if e == element)
        });
        if is_id && has_id {
            let msg = format!("Element {element} has too may ID attributes defined : {local}");
            let names = [Some(element), Some(local), None];
            self.note(ERROR, "DTD_MULTIPLE_ID", msg, names);
        }
    }

    /// Mixed content behind its `#PCDATA` (`xmlParseElementMixedContentDecl`, parser.c:6093-6180).
    /// `input` is the one its `(` stands in. `None` was reported.
    fn parse_mixed_content(&mut self, input: usize) -> Result<Option<Particle>, Error> {
        self.skip_blanks_pe()?;
        if self.peek() == Some(')') {
            self.same_input(input, CONTENT_BOUNDARY)?;
            self.next()?;
            if self.peek() == Some('*') {
                self.look()?;
            }
            let repeated = self.match_literal("*");
            return Ok(Some(Particle::mixed(Vec::new(), repeated)));
        }
        let mut names = Vec::new();
        while self.peek() == Some('|') {
            self.next()?;
            self.skip_blanks_pe()?;
            let Some(name) = self.parse_name_looking()? else {
                let msg = "xmlParseElementMixedContentDecl : Name expected".to_string();
                self.carry_on("NAME_REQUIRED", msg)?;
                return Ok(None);
            };
            names.push(name);
            self.skip_blanks_pe()?;
            self.look()?;
        }
        if !self.peek_is(")*") {
            let msg = "MixedContentDecl : '|' or ')*' expected".to_string();
            self.carry_on("MIXED_NOT_STARTED", msg)?;
            return Ok(None);
        }
        self.same_input(input, CONTENT_BOUNDARY)?;
        self.match_literal(")*");
        Ok(Some(Particle::mixed(names, true)))
    }

    /// A group of a content model behind its `(` (`xmlParseElementChildrenContentDeclPriv`,
    /// parser.c:6209-6506). `input` is the one the `(` stands in and `depth` counts the open
    /// groups. `None` was reported.
    fn parse_children_content(
        &mut self,
        input: usize,
        depth: usize,
    ) -> Result<Option<Particle>, Error> {
        if depth > if self.opts.huge { 2048 } else { 128 } {
            let msg = format!(
                "xmlParseElementChildrenContentDecl : depth {depth} too deep, use XML_PARSE_HUGE"
            );
            self.carry_on_named("ELEMCONTENT_NOT_FINISHED", msg, None, depth)?;
            return Ok(None);
        }
        let mut parts = Vec::new();
        let mut separator = None;
        loop {
            self.skip_blanks_pe()?;
            self.look()?;
            let Some(part) = self.parse_content_part(depth)? else {
                return Ok(None);
            };
            // Behind the first part a look comes before the blanks (parser.c:6251-6294).
            if parts.is_empty() {
                self.look()?;
            }
            parts.push(part);
            self.skip_blanks_pe()?;
            if parts.len() > 1 {
                self.look()?;
            }
            match self.peek() {
                Some(')') => break,
                Some(c @ (',' | '|')) => {
                    let first = *separator.get_or_insert(c);
                    if first != c {
                        let msg =
                            format!("xmlParseElementChildrenContentDecl : '{first}' expected");
                        self.carry_on_named("SEPARATOR_REQUIRED", msg, None, first as usize)?;
                        return Ok(None);
                    }
                }
                _ => {
                    let msg = "ContentDecl : ',' '|' or ')' expected".to_string();
                    self.carry_on("ELEMCONTENT_NOT_FINISHED", msg)?;
                    return Ok(None);
                }
            }
            self.next()?;
            self.look()?;
        }
        self.same_input(input, CONTENT_BOUNDARY)?;
        self.next()?; // ')'
        let mark = self.parse_occurrence()?;
        Ok(Particle::group(parts, separator == Some('|'), mark))
    }

    /// One part of a group: an element name with its mark, or a group in it.
    fn parse_content_part(&mut self, depth: usize) -> Result<Option<Particle>, Error> {
        if self.peek() == Some('(') {
            let input = self.input_id();
            self.next()?;
            return self.parse_children_content(input, depth + 1);
        }
        let Some(name) = self.parse_name_looking()? else {
            let msg = "ContentDecl : Name or '(' expected".to_string();
            self.carry_on("ELEMCONTENT_NOT_STARTED", msg)?;
            return Ok(None);
        };
        Ok(Some(Particle {
            kind: ParticleKind::Name(name),
            occurs: Occurs::from_mark(self.parse_occurrence()?),
        }))
    }

    /// The `?`, `*` or `+` behind a part of a content model.
    fn parse_occurrence(&mut self) -> Result<Option<char>, Error> {
        let mark = self.peek().filter(|c| matches!(c, '?' | '*' | '+'));
        if mark.is_some() {
            self.next()?;
        }
        Ok(mark)
    }

    /// AttlistDecl ::= '<!ATTLIST' S Name AttDef* S? '>'
    /// (`xmlParseAttributeListDecl`, parser.c:5950-6068), called behind the `<!`. Defaults are recorded in the model; the start
    /// tag inserts them.
    pub(super) fn parse_attlist_decl(&mut self, in_external: bool) -> Result<(), Error> {
        let input = self.input_id();
        if !self.match_literal("ATTLIST") {
            return Ok(());
        }
        self.required_space("Space required after '<!ATTLIST'")?;
        let Some(element) = self.parse_name_looking()? else {
            let msg = "ATTLIST: no name for Element".to_string();
            return self.carry_on("NAME_REQUIRED", msg);
        };
        self.skip_blanks_pe()?;
        self.look()?;
        let mut attrs: Vec<AttrDecl> = Vec::new();
        while self.peek() != Some('>') {
            let Some(attr) = self.parse_name_looking()? else {
                let msg = "ATTLIST: no name for Attribute".to_string();
                self.carry_on("NAME_REQUIRED", msg)?;
                break;
            };
            self.look()?;
            if !self.required_space("Space required after the attribute name")? {
                break;
            }
            let Some(atype) = self.parse_attr_type()? else {
                break;
            };
            self.look()?;
            if !self.required_space("Space required after the attribute type")? {
                break;
            }
            let mut default = self.parse_default_decl()?;
            self.look()?;
            // parser.c:6068: non-CDATA defaults are space-normalized.
            if atype != AttrType::CData {
                if let Some(v) = default.value() {
                    let normalized = dtd::normalize_space(v);
                    default = match default {
                        AttrDefault::Fixed(_) => AttrDefault::Fixed(normalized),
                        AttrDefault::Default(_) => AttrDefault::Default(normalized),
                        AttrDefault::Implied | AttrDefault::Required => default,
                    };
                }
            }
            if self.peek() != Some('>')
                && !self.required_space("Space required after the attribute default value")?
            {
                break;
            }
            // xmlAddDefAttrs/xmlAddSpecialAttr bookkeeping (parser.c:6090-6097):
            // a default is registerable only if this (element, attribute) pair
            // was not declared before (the attsSpecial guard, parser.c:1069);
            // every declaration records its type, first wins (xmlHashAdd2
            // refuses existing keys). The current declaration's type is added
            // AFTER the guard check, mirroring the call order.
            let key = (element.clone(), attr.clone());
            if let Some(v) = default.value() {
                if !self.dtd.special.contains_key(&key) {
                    self.dtd
                        .defaults
                        .push((element.clone(), attr.clone(), v.to_string()));
                }
            }
            self.dtd.special.entry(key).or_insert(atype.clone());
            // xmlSAX2AttributeDecl → xmlAddAttributeDecl (valid.c:1568) also
            // records the declaration in `dtd->attributes` under the SPLIT
            // QName key (element raw name, local, prefix) — the table
            // xmlIsID/xmlIsRef consult for ID/IDREF registration
            // (SAX2.c:2113). First wins (xmlHashAdd3, valid.c:1682); CDATA
            // entries stay in it (xmlCleanSpecialAttr only cleans attsSpecial).
            let (slocal, sprefix) = split_qname3(&attr);
            let dkey = (element.clone(), slocal, sprefix);
            self.dtd
                .attr_decls
                .entry(dkey.clone())
                .or_insert_with(|| atype.clone());
            // The same table's DEFAULT value. `xmlHasProp`'s DTD
            // branch (tree.c:6800-6811) hands back `attrDecl->defaultValue`,
            // which is NULL for #IMPLIED/#REQUIRED — so the entry is recorded
            // even when there is no value, and the FIRST declaration wins.
            // xmlAddAttributeDecl validates a LITERAL default
            // against its declared type BEFORE storing it (valid.c:2020-2028)
            // and NULLs an invalid one, so the DTD branch sees no default.
            // The check runs on the ALREADY-normalized value (parser.c:6025-6026
            // precedes the attributeDecl call at :6040-6043). The NULLing is
            // LOCAL to xmlAddAttributeDecl's parameter: the `defaults` push
            // above (xmlAddDefAttrs, parser.c:6047-6051) keeps the original
            // value.
            let stored_default = match default.value() {
                Some(v) if attr_default_valid(&atype, v) => Some(v.to_string()),
                _ => None,
            };
            let refused = default.value().filter(|_| stored_default.is_none());
            if !self.is_broken() {
                let names = [element.as_str(), &attr, &dkey.1];
                self.check_attribute_decl(in_external, names, &atype, refused);
            }
            let declaration = Declaration::Attribute {
                element: element.clone(),
                name: dkey.1.clone(),
                prefix: dkey.2.clone(),
                atype: atype.clone(),
                default: default.clone(),
                value: stored_default.clone(),
            };
            self.look()?;
            self.note_declaration(in_external, declaration);
            self.dtd.attr_defaults.entry(dkey).or_insert(stored_default);
            attrs.push(AttrDecl {
                name: attr,
                atype,
                default,
            });
        }
        if self.peek() == Some('>') {
            self.same_input(input, "Attribute list declaration doesn't start and stop")?;
            self.next()?;
        }
        self.dtd.attlists.push(AttlistDecl { element, attrs });
        Ok(())
    }

    /// AttType (`xmlParseAttributeType`, parser.c:5889-5921). `None` was reported.
    fn parse_attr_type(&mut self) -> Result<Option<AttrType>, Error> {
        for (keyword, atype) in [
            ("CDATA", AttrType::CData),
            ("IDREFS", AttrType::IdRefs),
            ("IDREF", AttrType::IdRef),
            ("ID", AttrType::Id),
            ("ENTITY", AttrType::Entity),
            ("ENTITIES", AttrType::Entities),
            ("NMTOKENS", AttrType::Nmtokens),
            ("NMTOKEN", AttrType::Nmtoken),
        ] {
            if self.match_literal(keyword) {
                return Ok(Some(atype));
            }
        }
        if !self.match_literal("NOTATION") {
            return self.parse_enumeration_type();
        }
        if !self.required_space("Space required after 'NOTATION'")? {
            return Ok(None);
        }
        self.parse_notation_type()
    }

    /// Add a token to those of an enumeration, which names each one once.
    fn add_token(&mut self, tokens: &mut Vec<String>, token: String, kind: &str) {
        if tokens.contains(&token) {
            let msg = format!("standalone: attribute {kind} value token {token} duplicated");
            let names = [Some(token.as_str()), None, None];
            self.note("validity error", "DTD_DUP_TOKEN", msg, names);
        } else {
            tokens.push(token);
        }
    }

    /// NotationType behind its keyword (`xmlParseNotationType`, parser.c:5700-5755).
    fn parse_notation_type(&mut self) -> Result<Option<AttrType>, Error> {
        if self.peek() != Some('(') {
            let msg = "NOTATION: Name expected here".to_string();
            self.carry_on("NOTATION_NOT_STARTED", msg)?;
            return Ok(None);
        }
        let mut names = Vec::new();
        loop {
            self.next()?; // '(' or '|'
            self.skip_blanks_pe()?;
            let Some(name) = self.parse_name_looking()? else {
                let msg = "Name expected in NOTATION declaration".to_string();
                self.carry_on("NAME_REQUIRED", msg)?;
                return Ok(None);
            };
            self.add_token(&mut names, name, "notation");
            self.skip_blanks_pe()?;
            if self.peek() != Some('|') {
                break;
            }
        }
        if self.peek() != Some(')') {
            let msg = "'>' required to close NOTATION declaration".to_string();
            self.carry_on("NOTATION_NOT_FINISHED", msg)?;
            return Ok(None);
        }
        self.next()?;
        Ok(Some(AttrType::Notation(names)))
    }

    /// Enumeration (`xmlParseEnumerationType`, parser.c:5771-5829). After a mistake the tokens
    /// read so far still make a type.
    fn parse_enumeration_type(&mut self) -> Result<Option<AttrType>, Error> {
        if self.peek() != Some('(') {
            let msg = "'(' required to start ATTLIST enumeration".to_string();
            self.carry_on("ATTLIST_NOT_STARTED", msg)?;
            return Ok(None);
        }
        let mut tokens = Vec::new();
        loop {
            self.next()?; // '(' or '|'
            self.skip_blanks_pe()?;
            let start = self.pos;
            let token = self.parse_nmtoken();
            let token = self.short_name(token, "NmToken")?;
            self.look_from(start)?;
            let Some(token) = token else {
                let msg = "NmToken expected in ATTLIST enumeration".to_string();
                self.carry_on("NMTOKEN_REQUIRED", msg)?;
                break;
            };
            self.add_token(&mut tokens, token, "enumeration");
            self.skip_blanks_pe()?;
            match self.peek() {
                Some('|') => {}
                Some(')') => {
                    self.next()?;
                    break;
                }
                _ => {
                    let msg = "')' required to finish ATTLIST enumeration".to_string();
                    self.carry_on("ATTLIST_NOT_FINISHED", msg)?;
                    break;
                }
            }
        }
        Ok(Some(tokens)
            .filter(|t| !t.is_empty())
            .map(AttrType::Enumerated))
    }

    /// DefaultDecl (`xmlParseDefaultDecl`, parser.c:5655-5689).
    fn parse_default_decl(&mut self) -> Result<AttrDefault, Error> {
        if self.match_literal("#REQUIRED") {
            return Ok(AttrDefault::Required);
        }
        if self.match_literal("#IMPLIED") {
            return Ok(AttrDefault::Implied);
        }
        let fixed = self.match_literal("#FIXED");
        let ready = if fixed {
            self.required_space("Space required after '#FIXED'")
        } else {
            Ok(true)
        };
        let mut value = ready.and_then(|_| self.parse_att_value(false, AttrRefCtx::Dtd));
        if value.is_err() && self.diag.last().is_some_and(|d| halts(d.code)) {
            self.go_on_without_text();
            value = Ok(None);
        }
        let Some(value) = self.go_on(value, None)? else {
            // It has the number of the error before it.
            let msg = "Attribute default value declaration error".to_string();
            self.carry_on("ATTRIBUTE_NOT_STARTED", msg)?;
            return Ok(AttrDefault::Implied);
        };
        Ok(if fixed {
            AttrDefault::Fixed(value)
        } else {
            AttrDefault::Default(value)
        })
    }
}

/// Whether libxml2 throws the rest of the input away after this error in the text of an entity
/// (`xmlHaltParser`). It doesn't when entities are nested too deeply (parser.c:2622-2628).
fn halts(code: &str) -> bool {
    code == "ENTITY_LOOP" || code == "RESOURCE_LIMIT: Maximum entity amplification factor exceeded"
}

impl Parser {
    /// The error about a colon in the name of an entity or a notation, which leaves the document
    /// well-formed.
    pub(super) fn forbid_colon(&mut self, kind: &str, name: &str) {
        if name.contains(':') {
            let msg = format!("colons are forbidden from {kind} names '{name}'");
            self.record_ns(
                self.pos,
                "NS_ERR_COLON",
                msg,
                [Some(name.to_string()), None, None],
            );
        }
    }

    /// NotationDecl ::= '<!NOTATION' S Name S ExternalID S? '>'
    /// (`xmlParseNotationDecl`, parser.c:5292-5357), called behind the `<!`.
    pub(super) fn parse_notation_decl(&mut self, in_external: bool) -> Result<(), Error> {
        let input = self.input_id();
        if !self.match_literal("NOTATION") {
            return Ok(());
        }
        if !self.required_space("Space required after '<!NOTATION'")? {
            return Ok(());
        }
        let Some(name) = self.parse_name_looking()? else {
            let msg = "NOTATION: Name expected here".to_string();
            return self.carry_on("NOTATION_NOT_STARTED", msg);
        };
        self.forbid_colon("notation", &name);
        if !self.required_space("Space required after the NOTATION name'")? {
            return Ok(());
        }
        let (public, uri) = self.parse_external_id(false)?;
        self.skip_blanks_pe()?;
        if self.peek() != Some('>') {
            let msg = "'>' required to close NOTATION declaration".to_string();
            return self.carry_on("NOTATION_NOT_FINISHED", msg);
        }
        self.same_input(input, "Notation declaration doesn't start and stop")?;
        self.next()?;
        if self.is_broken() {
            return Ok(());
        }
        // valid.c:2443-2448, raised without the parser's place.
        let again =
            |d: &Declaration| matches!(d, Declaration::Notation { name: n, .. } if *n == name);
        if self.declarations(in_external).iter().any(again) {
            self.flush_ns_rows();
            crate::pipeline::report(&[format!(
                "validity error : xmlAddNotationDecl: {name} already defined"
            )]);
        }
        let declaration = Declaration::Notation {
            name: name.clone(),
            public,
            system: uri.clone(),
        };
        self.note_declaration(in_external, declaration);
        self.dtd.notations.insert(name, uri.unwrap_or_default());
        Ok(())
    }
}

impl Parser {
    /// `xmlAddID` (valid.c:2660-2740): only the first of two equal ids counts.
    fn add_id(
        &mut self,
        elem: crate::tree::NodeId,
        attr: crate::tree::NodeId,
        value: &str,
        told_at: Option<usize>,
    ) {
        // After a fatal error libxml2 builds no tree, and so finds no ids.
        let told_at = told_at.filter(|_| !value.is_empty() && !self.is_broken());
        if self.doc.add_id(value, attr) {
            return;
        }
        if let Some(pos) = told_at {
            let name = self.doc.get(elem).name.clone();
            let msg = format!("ID {value} already defined");
            self.note_validity(pos, Some(&name), "DTD_ID_REDEFINED", msg, value);
        }
    }

    /// Register a start-tag attribute in the document's ID/IDREF tables at
    /// tree-build time (SAX2.c:2087-2121, xmlSAX2AttributeNs), or when it was
    /// copied with the content of an entity. `told_at` is the place for the
    /// messages, which a copy doesn't give. The value is a
    /// single text node — under NOENT every attribute has at most one, so an
    /// empty value simply reaches the registration with "" and is refused
    /// there for IDs (xmlAddIDInternal, valid.c:2190) but accepted for refs
    /// (xmlAddRef has no such check).
    ///
    /// * `xml:id` (prefix "xml" + local "id", SAX2.c:2098-2111): registered
    ///   with or without a DTD. A non-NCName value only raises the non-fatal
    ///   `xmlErrId` warning (XML_ERR_ERROR level, valid.c level — stderr),
    ///   which is ignored; the value is registered either way.
    /// * Otherwise the DTD decides via [`Dtd::attr_decls`]: `xmlIsID`
    ///   (valid.c:2326) looks the type up under the element's FULL QName and
    ///   registers ID-typed attributes; `xmlIsRef` (valid.c:2658) looks it up
    ///   under the element's STORED name — for a prefix-bound element that is
    ///   the local name, so a prefixed ATTLIST declaration is not found for
    ///   IDREFs. That libxml2 inconsistency is reproduced as-is.
    /// * ENTITY-typed attributes are registered nowhere in the
    ///   non-validating path (both xmlIsID and xmlIsRef reject them).
    pub(super) fn register_id_ref(
        &mut self,
        elem: crate::tree::NodeId,
        attr: crate::tree::NodeId,
        told_at: Option<usize>,
    ) {
        // The attribute's name and value were MOVED into the node by the
        // start-tag road (the parser hands ownership over), so they are read
        // back from it. The node's name IS the key xmlIsID/xmlIsRef use: the
        // local name for a bound prefix, the full "prefix:local" the start tag
        // stored for an undefined one (SAX2.c:2341 → attr->ns == NULL → the
        // lookup prefix is NULL), the local name unprefixed.
        let prefix = self
            .doc
            .get(attr)
            .ns
            .map(|ns| self.doc.get(ns).name.clone());
        if prefix.as_deref() == Some("xml") && self.doc.get(attr).name == "id" {
            let value = self.doc.get(attr).value.clone().unwrap_or_default();
            let invalid = !crate::templates::validate_ncname(value.trim_matches(is_blank));
            if let Some(pos) = told_at.filter(|_| invalid && !self.is_broken()) {
                let msg = format!("xml:id : attribute value {value} is not an NCName");
                self.note_validity(pos, None, "DTD_XMLID_VALUE", msg, &value);
            }
            self.add_id(elem, attr, &value, told_at);
            return;
        }
        // An EMPTY declaration table makes BOTH xmlIsID/xmlIsRef lookups miss
        // (valid.c:2954 finds nothing), so the key rebuilds and the two
        // lookups below are skipped — the xml:id arm above is the only
        // registration that can fire without declarations, and this runs once
        // per attribute of every start tag.
        if self.dtd.attr_decls.is_empty() {
            return;
        }
        let aname = self.doc.get(attr).name.clone();
        let avalue = self.doc.get(attr).value.clone().unwrap_or_default();
        let fullelem = self.full_element_name(elem);
        if matches!(
            self.dtd.qattr_type(&fullelem, &aname, prefix.as_deref()),
            Some(AttrType::Id)
        ) {
            self.add_id(elem, attr, &avalue, told_at);
            return;
        }
        let stored = self.doc.get(elem).name.clone();
        if matches!(
            self.dtd.qattr_type(&stored, &aname, prefix.as_deref()),
            Some(AttrType::IdRef) | Some(AttrType::IdRefs)
        ) {
            self.doc.add_ref(&avalue, attr);
        }
    }

    /// Insert the DTD's default attributes for the start tag being parsed
    /// (DTDATTR; 2.11.9 parser.c:9510-9587). Namespace defaults are pushed as
    /// real declarations; plain defaults are appended AFTER the explicit
    /// attributes — the atts array order is the tree's attribute order —
    /// unless an explicit attribute with the same (local, prefix) is already
    /// there (parser.c:9556-9560), regardless of whether the prefix is
    /// defined (probed: probe 110). Undefined-prefix defaults are pushed and
    /// rejected by the start-tag check loop like any other attribute
    /// (parser.c:9600) — the gated error in `parse_element`
    /// raises it.
    ///
    /// DTDATTR gates only the PLAIN defaults: libxml2 counts them
    /// in `nb_defaulted` and trims the atts array by that count when
    /// XML_COMPLETE_ATTRS is clear (SAX2.c:2372), while namespace defaults go
    /// into the namespace table via nsPush with no gate (parser.c:9527-9550)
    /// and are inserted regardless.
    pub(super) fn apply_dtd_defaults(
        &mut self,
        elem: crate::tree::NodeId,
        eprefix: &Option<String>,
        elocal: &str,
    ) {
        if self.dtd.defaults.is_empty() {
            return;
        }
        // Match on the split DTD element name (xmlAddDefAttrs splits with
        // xmlSplitQName3 at declaration time, parser.c:1084); collect first so
        // the DTD borrow ends before the tree is mutated.
        let matched: Vec<(String, String)> = self
            .dtd
            .defaults
            .iter()
            .filter(|(elem_raw, _, _)| {
                let (dlocal, dprefix) = split_qname3(elem_raw);
                dlocal == elocal && dprefix == *eprefix
            })
            .map(|(_, attr_raw, value)| (attr_raw.clone(), value.clone()))
            .collect();
        for (attr_raw, value) in matched {
            let (aname, aprefix) = split_qname3(&attr_raw);
            if aname == "xmlns" && aprefix.is_none() {
                // Default-namespace declaration (parser.c:9068-9072): pushed
                // without the reserved-URI checks the explicit path makes
                // (parser.c:8907-8922), unless the element declares one. It
                // lands on the in-scope stack too (parser.c:9527-9550 pushes
                // DTD namespace defaults), so the element's children resolve
                // through it.
                if !self.elem_declares_ns(elem, "") {
                    let decl = self.doc.add_namespace(elem, "", &value);
                    self.stamp(decl);
                    self.ns_stack.push((String::new(), decl));
                }
            } else if aprefix.as_deref() == Some("xmlns") {
                // `xmlns:aname` declaration (parser.c:9073-9078). The `xml`
                // prefix is never pushed (parser.c:1709) and silently vanishes.
                if aname != "xml" && !self.elem_declares_ns(elem, &aname) {
                    let decl = self.doc.add_namespace(elem, &aname, &value);
                    self.stamp(decl);
                    self.ns_stack.push((aname.clone(), decl));
                }
            } else if self.opts.dtdattr {
                // Plain default attribute (2.11.9 parser.c:9552-9585), gated
                // by DTDATTR (SAX2.c:2372 trims the completed atts array by
                // `nb_defaulted` when XML_COMPLETE_ATTRS is clear — task
                // ). The default is suppressed when an explicit attribute
                // with the same (local, prefix) is already in the list —
                // whether or not the prefix is defined (probed: probe 110, the
                // oracle keeps only the explicit attribute; 2.16's attrHash
                // gate at parser.c:9160-9166 differs, the oracle wins).
                // The tag's scratch attribute list — the same one the explicit
                // attributes were collected into, so the duplicate check sees
                // them and the default lands in tree order after them.
                let dup = self
                    .tag_atts
                    .iter()
                    .any(|(l, p, _)| l == &aname && p.as_deref() == aprefix.as_deref());
                if !dup {
                    self.tag_atts.push((aname, aprefix, value));
                }
            }
        }
    }
}

impl Parser {
    /// The `attsSpecial` entry for a start-tag attribute (parser.c:8589-8592):
    /// an exact QName match against the raw DTD names — the document's
    /// (prefix, local) pair must reconstruct the DTD string
    /// (`xmlStrQEqual`, xmlstring.c:181). Returns None for CDATA declarations
    /// (cleaned from the table, parser.c:10493) and for undeclared attributes
    /// ("treated as if declared CDATA", parser.c:4043).
    pub(super) fn special_attr_type(
        &self,
        eprefix: &Option<String>,
        elocal: &str,
        aprefix: &Option<String>,
        alocal: &str,
    ) -> Option<crate::parse::dtd::AttrType> {
        // An EMPTY attsSpecial table can never match, so the raw-name
        // rebuild below is skipped — a start tag pays for this lookup once
        // per attribute, and most documents declare no special types.
        if self.dtd.special.is_empty() {
            return None;
        }
        let elem_raw = match eprefix {
            None => elocal.to_string(),
            Some(p) => format!("{p}:{elocal}"),
        };
        let attr_raw = match aprefix {
            None => alocal.to_string(),
            Some(p) => format!("{p}:{alocal}"),
        };
        self.dtd.special_type(&elem_raw, &attr_raw).cloned()
    }
}
