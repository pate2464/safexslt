//! Entities: declarations, references, expansion and its limits (libxml2 parser.c, entities.c).

use super::*;

/// Stacked entity inputs and nested attribute-value references, WITHOUT XML_PARSE_HUGE: the 40th
/// one is rejected, the 39th parses. libxml2 2.11.9 raises "Maximum entity nesting depth exceeded"
/// from three sites that all carry the same pair of numbers — `inputNr > 40` in xmlPushInput
/// (parser-2.11.9.c:2266) and `depth > 40` in the entity decoders (:2622, :12643, :12940). PROBED /
/// `probe3.py` / `probe4.py`: 39 general-entity splices in content, 39 references inside an ATTLIST
/// default and 39 nested external parameter entities all parse, the 40th of each fails.
pub(super) const ENTITY_LIMIT: usize = 40;

/// The same two numbers with XML_PARSE_HUGE (`--huge`, xsltproc.c:736-738):
/// 99 parse, the 100th fails (probed, same three roads).
///
/// OUR COUNTERS read one entry HIGHER than libxml2's at the same point (the splice stack already
/// holds the frame the check is about to reject), so the constant carries libxml2's own number and
/// every site compares `>=`: the 40th splice / reference is the one that fails. Probed with the
/// release binary: 38 parse and 39 fail at `ENTITY_LIMIT - 1`, so the constants are the judge's
/// numbers.
pub(super) const ENTITY_LIMIT_HUGE: usize = 100;

/// Amplification guard (xmlParserEntityCheck, parser.c:434-477 in 2.16 /
/// 10.9 in 2.11.9): a total expansion over
/// XML_PARSER_ALLOWED_EXPANSION whose ratio to the consumed input exceeds
/// maxAmpl (XML_MAX_AMPLIFICATION_DEFAULT, parserInternals.c:60) is fatal.
pub(super) const XML_PARSER_ALLOWED_EXPANSION: u64 = 1_000_000;

/// Fixed cost added to every expansion "to discourage attacks with short
/// entities" (parser.c:169).
pub(super) const XML_ENT_FIXED_COST: u64 = 20;

/// Default maximum entity amplification factor (parserInternals.c:60).
pub(super) const MAX_AMPLIFICATION: u64 = 5;

const LOOP: &str = "Detected an entity reference loop";

/// The stacked-entity limit for the options in hand: every road
/// (content splices, ATTLIST defaults, external parameter entities) rejects
/// the 40th input, or the 100th under XML_PARSE_HUGE.
pub(super) fn entity_limit(huge: bool) -> usize {
    if huge {
        ENTITY_LIMIT_HUGE
    } else {
        ENTITY_LIMIT
    }
}

impl Parser {
    /// TextDecl (`xmlParseTextDecl`, parser.c:6873-6977), called at `<?xml`. The answer is the
    /// version. Unlike in the XML declaration the encoding is required.
    pub(super) fn parse_text_decl(&mut self) -> Result<String, Error> {
        const DEFAULT: &str = "1.0";
        if !self.peek_at(5).is_some_and(is_blank) {
            let msg = "Text declaration '<?xml' required".to_string();
            self.carry_on("XMLDECL_NOT_STARTED", msg)?;
            return Ok(DEFAULT.to_string());
        }
        self.match_literal("<?xml");
        self.skip_blanks();
        let version = self.parse_version_info()?;
        if version.is_some() && self.skip_blanks() == 0 {
            self.carry_on("SPACE_REQUIRED", "Space needed here".to_string())?;
        }
        // parser.c:6943: any error before this one stands for it.
        if self.parse_encoding_decl()?.is_none() && !self.has_errors() {
            let msg = "Missing encoding in text declaration".to_string();
            self.carry_on("MISSING_ENCODING", msg)?;
        }
        self.skip_blanks();
        if !self.match_literal("?>") {
            let msg = "parsing XML declaration: '?>' expected".to_string();
            self.carry_on("XMLDECL_NOT_FINISHED", msg)?;
            while let Some(c) = self.peek() {
                self.bump();
                if c == '>' {
                    break;
                }
            }
        }
        Ok(version.unwrap_or_else(|| DEFAULT.to_string()))
    }
}

impl Parser {
    /// `xmlParserEntityCheck` (parser.c:777-817) for a reference whose text is `len` long: the size of
    /// all that was expanded in this context may not be out of proportion to what was read in it.
    ///
    /// External entities count as read, texts put into the input don't. The size of an entity that
    /// has references itself holds what they expanded to, so nested ones are caught before their
    /// expansion grows beyond the limit.
    pub(super) fn charge(&mut self, len: u64) -> Result<(), Error> {
        let consumed = (self.pos as u64)
            .saturating_sub(self.context.spliced)
            .saturating_add(self.context.external_size);
        let expanded = self
            .context
            .expanded
            .saturating_add(len)
            .saturating_add(XML_ENT_FIXED_COST);
        self.context.expanded = expanded;
        if expanded > XML_PARSER_ALLOWED_EXPANSION && expanded / MAX_AMPLIFICATION > consumed {
            return Err(self.give_up(
                "RESOURCE_LIMIT: Maximum entity amplification factor exceeded",
                "Maximum entity amplification factor exceeded",
            ));
        }
        Ok(())
    }

    /// Splice a parameter entity's content into the input at `pos` and push a
    /// frame (the XML_ENT_EXPANDING push, parser.c:7685-7696). No popping here:
    /// libxml2 pops a PE input only at the loop's EOF check (xmlPopPE,
    /// parser.c:2384, called from 6796/7099/8053), so an exhausted-but-still
    /// stacked input still counts towards the depth (inputNr) — the enclosing
    /// loops pop exhausted frames instead.
    pub(super) fn splice_pe(
        &mut self,
        content: &str,
        name: &str,
        uri: Option<String>,
        external: bool,
    ) -> Result<(), Error> {
        // No pop here: libxml2 pops a PE input only at the loop's EOF check,
        // so an exhausted-but-still-stacked input still counts towards the
        // depth (inputNr). The enclosing loops pop exhausted frames instead.
        // The limit follows XML_PARSE_HUGE (`xsltproc --huge`).
        if self.pe_stack.len() >= entity_limit(self.opts.huge) {
            return Err(self.give_up(
                "RESOURCE_LIMIT: Maximum entity nesting depth exceeded",
                "Maximum entity nesting depth exceeded",
            ));
        }
        let text: Arc<[char]> = content.chars().collect();
        let len = text.len();
        self.charge(len as u64)?;
        self.context.spliced += len as u64;
        for f in self.pe_stack.iter_mut() {
            f.end += len;
        }
        let end = self.pos + len;
        let line = self.line();
        for (outer, _) in self.line_outer.iter_mut() {
            *outer += len; // line() dropped those that end here
        }
        self.line_outer.push((end, line));
        (self.line_anchor, self.line_base) = (self.pos, 1);
        self.input.splice(self.pos..self.pos, text.iter().copied());
        self.note_expanded(len);
        self.limit = end;
        self.last_input += 1;
        self.pe_stack.push(PeFrame {
            id: self.last_input,
            end,
            text,
            name: name.to_string(),
            uri,
            external,
            raw_len: len,
        });
        Ok(())
    }
}

impl Parser {
    /// PEReference (`xmlParsePEReference`, parser.c:7881-8052), called at the `%`. The text of the
    /// entity becomes the current input.
    pub(super) fn parse_peref(&mut self) -> Result<(), Error> {
        self.next()?; // '%'
        let Some(name) = self.parse_name_looking()? else {
            return self.carry_on("PEREF_NO_NAME", "PEReference: no name".to_string());
        };
        if self.peek() != Some(';') {
            let msg = "PEReference: expecting ';'".to_string();
            return self.carry_on("PEREF_SEMICOL_MISSING", msg);
        }
        self.next()?;
        match self.dtd.parameters.get(&name).cloned() {
            None => self.undeclared_parameter_entity(&name),
            Some(EntityDecl::ExternalParameter { .. }) if self.opts.alone => return Ok(()),
            // The entity is still being read.
            Some(_) if self.pe_stack.iter().any(|f| f.name == name) => {
                return Err(self.give_up("ENTITY_LOOP", LOOP));
            }
            Some(EntityDecl::ExternalParameter { uri, public }) => {
                let loaded = match &uri {
                    Some(uri) => load_resource(Some(uri), public.as_deref(), self.opts.nonet)?,
                    None => None,
                };
                // The name is the one of the file that was opened, which `--path` may have
                // changed; the declarations in it are relative to that.
                let Some((opened, text)) = loaded else {
                    if uri.is_some() {
                        self.warn_not_loaded(uri.as_deref(), public.as_deref());
                    }
                    return Ok(());
                };
                self.splice_pe(&text, &name, Some(opened), true)?;
                self.parse_spliced_text_decl()?;
            }
            Some(decl) => {
                if let EntityDecl::InternalParameter(value) = decl {
                    let uri = self.current_file_uri().map(str::to_string);
                    self.splice_pe(&value, &name, uri, false)?;
                }
            }
        }
        // Only now, so that the first reference to an entity nobody declared is an error.
        self.dtd.has_perefs = true;
        Ok(())
    }

    /// The TextDecl check of an external PE (2.11.9 parser.c:8045-8048): the
    /// declaration must sit at the very start of the spliced content, and the
    /// spliced input ends at the entity's content end — a blank past that end
    /// is not readable (libxml2's entity input has no NUL beyond its end), so
    /// `<?xml` must be followed by a blank INSIDE the frame region.
    pub(super) fn parse_spliced_text_decl(&mut self) -> Result<(), Error> {
        let at_decl = self
            .pe_stack
            .last()
            .is_some_and(|f| f.end > self.pos && self.pos + 6 <= f.end)
            && self.peek_is("<?xml")
            && self.peek_at(5).is_some_and(is_blank);
        if at_decl {
            self.parse_text_decl()?;
        }
        Ok(())
    }
}

impl Parser {
    /// The undeclared-entity rule, INLINED at 2.11.9 parser.c:7946 for PEs and
    /// :7596-7611 (xmlParseEntityRef) for general references — there is NO
    /// `xmlHandleUndeclaredEntity` helper in 2.11.9 (that is a 2.16 refactoring):
    /// an undeclared entity is fatal only for standalone='yes' or
    /// a document with no external subset and no PE references seen yet;
    /// otherwise it is a non-fatal message (ignored) and the reference produces
    /// NOTHING. Used for BOTH parameter-entity references ([`parse_peref`]) and
    /// undeclared GENERAL-entity references ([`expand_content_entity`]
    /// and [`expand_entity_into`], probed). Timing matters: 2.11.9 sets hasPErefs
    /// at the END of xmlParsePEReference (:8052), AFTER this check (:7946), so the
    /// FIRST undeclared `%pe;` sees hasPErefs==0 — [`Parser::parse_peref`] sets
    /// the flag on completion for exactly that reason (probed).
    ///
    /// The context that reads the text of an entity knows nothing of a DTD, so there it is always
    /// fatal. The answer is whether the document is still well-formed.
    pub(super) fn handle_undeclared_entity(&mut self, name: &str) -> Result<bool, Error> {
        let msg = format!("Entity '{name}' not defined");
        if self.in_entity_content()
            || self.standalone
            || (!self.dtd.has_external_subset && !self.dtd.has_perefs)
        {
            self.carry_on_named("UNDECLARED_ENTITY", msg, Some(name), 0)?;
            Ok(false)
        } else {
            let names = [Some(name), None, None];
            self.note("parser error", "WAR_UNDECLARED_ENTITY", msg, names);
            Ok(true)
        }
    }

    /// A reference to a parameter entity nobody declared (parser.c:7936-7966 and :8213-8238). It
    /// breaks the document under the same condition as one to a general entity, and is a warning
    /// otherwise. libxml2 reads on after both.
    fn undeclared_parameter_entity(&mut self, name: &str) {
        let msg = format!("PEReference: %{name}; not found");
        let names = [Some(name), None, None];
        if self.standalone || (!self.dtd.has_external_subset && !self.dtd.has_perefs) {
            self.record("UNDECLARED_ENTITY", msg, false);
            self.name_last(names.map(|n| n.map(str::to_owned)), 0);
        } else {
            self.note("parser warning", "WAR_UNDECLARED_ENTITY", msg, names);
        }
    }

    /// Expand a general entity reference into an attribute value
    /// (xmlLookupGeneralEntity + xmlExpandEntityInAttValue, parser.c:7432/3836).
    /// `ctx` says which caller reached it — only [`AttrRefCtx::StartTag`]
    /// raises the tolerated-undeclared ENTITY_REF node.
    pub(super) fn expand_entity_into(
        &mut self,
        out: &mut String,
        name: &str,
        expanding: &mut Vec<String>,
        depth: usize,
        ctx: AttrRefCtx,
    ) -> Result<(), Error> {
        // The same 39/99 pair as the splice roads (probed: an ATTLIST
        // default whose chain is 39 references deep parses, 40 fails). `depth`
        // is the nesting level MINUS ONE, so `>=` rejects the 40th reference.
        // The texts around this value count too: 39 references in an attribute that is itself in
        // the text of an entity parse, 40 don't.
        if self.waiting.len() + depth >= entity_limit(self.opts.huge) {
            return Err(self.give_up(
                "RESOURCE_LIMIT: Maximum entity nesting depth exceeded",
                "Maximum entity nesting depth exceeded",
            ));
        }
        // Predefined entities override any declaration (parser.c:7436).
        match name {
            "amp" => {
                out.push('&');
                return Ok(());
            }
            "lt" => {
                out.push('<');
                return Ok(());
            }
            "gt" => {
                out.push('>');
                return Ok(());
            }
            "apos" => {
                out.push('\'');
                return Ok(());
            }
            "quot" => {
                out.push('"');
                return Ok(());
            }
            _ => {}
        }
        let looping = expanding.iter().any(|e| e == name);
        // Cloned so the mutable-borrowed methods below don't fight the match.
        match self.dtd.entities.get(name).cloned() {
            // Undeclared GENERAL entity — the SAME WFC rule as the content
            // path: this routine is reached through xmlParseEntityRef from
            // xmlParseAttValueComplex (start-tag attribute values, parser.c:
            // 3968) and from the DTD att-value path (xmlParseDefaultDecl →
            // xmlParseAttValue), so FATAL iff standalone or no escape;
            // otherwise the reference contributes NOTHING to the value (probed
            // p2/p3/p5/p8/p10/p11).
            None
            | Some(EntityDecl::InternalParameter(_))
            | Some(EntityDecl::ExternalParameter { .. }) => {
                if self.handle_undeclared_entity(name)? {
                    // Tolerated: the reference contributes nothing.
                    // The START-TAG caller additionally raises the node: xmlParseEntityRef's
                    // tolerated branch calls
                    // sax->reference when inSubset == 0 (parser.c:7605-7609) →
                    // xmlSAX2Reference → xmlAddChild(ctxt->node, ref)
                    // (SAX2.c:2518-2520). ctxt->node is the PARENT while the
                    // child's attributes parse — the node lands in the parent
                    // BEFORE the element (probed p10/p11/p1-two-refs/
                    // p2-text-before) — and is NULL for the root element,
                    // which adds NO node (probed rootattr.xml). `open` is
                    // empty exactly for the root element's start tag, so
                    // that is the ctxt->node == NULL case. The DTD caller
                    // (inSubset != 0) and nested refs (xmlParseStringEntityRef,
                    // parser.c:7791-7803) never raise it.
                    if ctx == AttrRefCtx::StartTag && !self.open.is_empty() {
                        let parent = self.current_parent();
                        let r = self.doc.push_entity_ref(parent, name);
                        self.stamp(r);
                    }
                }
                Ok(())
            }
            Some(EntityDecl::ExternalGeneralUnparsed { .. }) => self.refuse_unparsed(name),
            Some(EntityDecl::ExternalGeneralParsed { .. }) => {
                let msg = format!("Attribute references external entity '{name}'");
                self.carry_on_named("ENTITY_IS_EXTERNAL", msg, Some(name), 0)
            }
            Some(EntityDecl::InternalGeneral(value)) => {
                if value.contains('<') {
                    // parser.c:7832-7841: looked at with every reference, also one that loops.
                    let msg = format!("'<' in entity '{name}' is not allowed in attributes values");
                    self.carry_on_named("LT_IN_ATTRIBUTE", msg, Some(name), 0)?;
                }
                if looping {
                    return Err(self.give_up("ENTITY_LOOP", LOOP));
                }
                // parser.c:3981 charges ent->length + XML_ENT_FIXED_COST for every occurrence of a
                // declared general entity reference in an attribute value, BEFORE the recursion;
                // nested occurrences are charged the same way inside xmlStringDecodeEntitiesInt
                // (:2677). `value.len()` is the stored replacement text's byte length — general
                // references stay raw in values, so this is the charge libxml2 adds per occurrence
                // (probed: a 15-level attribute chain fails, a 14-level one passes).
                self.charge(value.len() as u64)?;
                expanding.push(name.to_string());
                let result = self.expand_entity_value(out, &value, expanding, depth + 1);
                expanding.pop();
                result
            }
        }
    }

    /// Walk a stored entity value (charrefs already expanded, general refs kept
    /// raw as `&name;`), expanding nested references into `out`.
    pub(super) fn expand_entity_value(
        &mut self,
        out: &mut String,
        value: &str,
        expanding: &mut Vec<String>,
        depth: usize,
    ) -> Result<(), Error> {
        let chars: Vec<char> = value.chars().collect();
        let mut i = 0;
        while let Some(&c) = chars.get(i) {
            if c != '&' {
                out.push(c);
                i += 1;
                continue;
            }
            // The declaration expanded one layer of character references; what it wrote as
            // `&#38;#60;` is a reference now, and its character is plain text.
            if chars.get(i + 1) == Some(&'#') {
                let Some(c) = self.string_charref(&chars, &mut i)? else {
                    return Ok(());
                };
                out.push(c);
                continue;
            }
            i += 1;
            let from = i;
            while chars.get(i).is_some_and(|d| is_name_char(*d)) {
                i += 1;
            }
            let name: String = chars[from..i].iter().collect();
            if name.is_empty() || chars.get(i) != Some(&';') {
                return Err(xml("ENTITY_CHAR_ERROR"));
            }
            i += 1;
            // Nested reference inside the entity's replacement text: libxml2
            // expands these through xmlParseStringEntityRef (parser.c:7710),
            // which never raises sax->reference — no node.
            self.expand_entity_into(out, &name, expanding, depth, AttrRefCtx::Nested)?;
        }
        Ok(())
    }

    /// EntityDecl (`xmlParseEntityDecl`, parser.c:5376-5629), called behind the `<!`.
    /// `in_external` tells which subset the declaration belongs to.
    pub(super) fn parse_entity_decl(&mut self, in_external: bool) -> Result<(), Error> {
        let input = self.input_id();
        if !self.match_literal("ENTITY") {
            return Ok(());
        }
        self.required_space("Space required after '<!ENTITY'")?;
        let is_parameter = self.peek() == Some('%');
        if is_parameter {
            self.next()?;
            self.required_space("Space required after '%%'")?;
        }
        let Some(name) = self.parse_name_looking()? else {
            let msg = "xmlParseEntityDecl: no name".to_string();
            return self.carry_on("NAME_REQUIRED", msg);
        };
        self.forbid_colon("entities", &name);
        let blanks = self.required_space("Space required after the entity name");
        self.go_on(blanks, true)?;
        self.in_entity_decl = true;
        if let Some(quote) = self.peek().filter(|c| matches!(c, '"' | '\'')) {
            let in_document = !in_external && self.pe_stack.is_empty();
            if let Some((value, raw)) = self.parse_entity_value(quote, in_document)? {
                let decl = if is_parameter {
                    EntityDecl::InternalParameter(value)
                } else {
                    EntityDecl::InternalGeneral(value)
                };
                self.declare_entity(name.clone(), decl, (Some(raw), None), in_external);
            }
        } else {
            self.parse_external_entity(&name, is_parameter, in_external)?;
        }
        self.skip_blanks_pe()?;
        if self.peek() != Some('>') {
            let msg = format!("xmlParseEntityDecl: entity {name} not terminated");
            self.carry_on_named("ENTITY_NOT_FINISHED", msg, Some(&name), 0)?;
            return Err(xml("ENTITY_NOT_FINISHED"));
        }
        self.same_input(input, "Entity declaration doesn't start and stop")?;
        self.next()?;
        Ok(())
    }

    /// The rest of the declaration of an entity that has no value but an id (parser.c:5441-5593).
    fn parse_external_entity(
        &mut self,
        name: &str,
        is_parameter: bool,
        in_external: bool,
    ) -> Result<(), Error> {
        let (public, system) = self.parse_external_id(true)?;
        if public.is_none() && system.is_none() {
            let msg = "Entity value required".to_string();
            self.carry_on("VALUE_REQUIRED", msg)?;
        }
        // The id is resolved against the file with the declaration (SAX2.c:565-599).
        let mut uri = None;
        // An invalid URI, one with a space for example, leaves the document well-formed, but the
        // entity has no address then, and a parameter entity isn't declared at all.
        let invalid = system.as_deref().filter(|u| !uri_reference_is_valid(u));
        if let Some(u) = invalid {
            let msg = format!("Invalid URI: {u}");
            self.note("parser error", "INVALID_URI", msg, [Some(u), None, None]);
        } else if let Some(u) = &system {
            if u.contains('#') {
                self.carry_on("URI_FRAGMENT", "Fragment not allowed".to_string())?;
            }
            uri = build_uri(u, self.current_file_uri());
            if uri.as_ref().is_some_and(|r| r.len() > MAX_URI_LENGTH) {
                return Err(xml("RESOURCE_LIMIT: URI too long"));
            }
        }
        let decl = if is_parameter {
            if invalid.is_some() || system.is_none() {
                return Ok(());
            }
            EntityDecl::ExternalParameter { uri, public }
        } else {
            if self.peek() != Some('>') {
                self.required_space("Space required before 'NDATA'")?;
            }
            if self.match_literal("NDATA") {
                self.required_space("Space required after 'NDATA'")?;
                EntityDecl::ExternalGeneralUnparsed {
                    uri,
                    system: system.clone(),
                    public,
                    notation: self.parse_name_looking()?.unwrap_or_default(),
                }
            } else {
                EntityDecl::ExternalGeneralParsed {
                    uri,
                    system: system.clone(),
                    public,
                }
            }
        };
        self.declare_entity(name.to_string(), decl, (None, system), in_external);
        Ok(())
    }

    /// EntityValue (`xmlParseEntityValue`, parser.c:3735-3880), called at its `quote`: the value
    /// with character and parameter references replaced, and the text as it stands. `None` was
    /// reported. `in_document` forbids parameter references.
    fn parse_entity_value(
        &mut self,
        quote: char,
        in_document: bool,
    ) -> Result<Option<(String, String)>, Error> {
        self.next()?;
        self.look()?;
        let mut raw = String::new();
        let too_much = self.too_much_at(self.pos);
        while let Some(c) = self.peek().filter(|c| is_char(*c as u32) && *c != quote) {
            raw.push(c);
            self.bump();
            self.look()?;
            if self.pos >= too_much {
                return Err(self.too_much());
            }
            if raw.len() > self.accum_limit() {
                let msg = "entity value too long".to_string();
                self.carry_on("ENTITY_NOT_FINISHED", msg)?;
                return Ok(None);
            }
        }
        if self.peek() != Some(quote) {
            self.report_stop();
            let msg = "EntityValue: \" or ' expected".to_string();
            self.carry_on("ENTITY_NOT_FINISHED", msg)?;
            return Ok(None);
        }
        self.bump();
        if !self.check_entity_value(&raw, in_document)? {
            return Ok(None);
        }
        let mut value = String::new();
        let whole = self.walk_entity_value(&mut value, &raw, &mut Vec::new(), 1)?;
        Ok(whole.then_some((value, raw)))
    }

    /// Whether every `%` and `&` in the value of an entity starts a reference that may stand
    /// there (parser.c:3817-3853). A mistake is reported.
    fn check_entity_value(&mut self, raw: &str, in_document: bool) -> Result<bool, Error> {
        let chars: Vec<char> = raw.chars().collect();
        let mut i = 0;
        while let Some(&c) = chars.get(i) {
            i += 1;
            if c != '%' && (c != '&' || chars.get(i) == Some(&'#')) {
                continue;
            }
            let name = Self::scan_name_chars(&chars, &mut i);
            let long = name
                .as_ref()
                .is_some_and(|name| self.is_long_name(name.len()));
            if long {
                self.long_name("NCName")?;
            }
            if long || name.is_none() || chars.get(i) != Some(&';') {
                let msg = format!("EntityValue: '{c}' forbidden except for entities references");
                self.carry_on_named("ENTITY_CHAR_ERROR", msg, None, c as usize)?;
                return Ok(false);
            }
            if c == '%' && in_document {
                let msg = "PEReferences forbidden in internal subset".to_string();
                self.carry_on("ENTITY_PE_INTERNAL", msg)?;
                return Ok(false);
            }
            i += 1;
        }
        Ok(true)
    }

    /// Declare an entity. `written` is an internal one's value and an external one's system id
    /// as they stand in the document, which only [`Prolog`] keeps.
    fn declare_entity(
        &mut self,
        name: String,
        decl: EntityDecl,
        written: (Option<String>, Option<String>),
        in_external: bool,
    ) {
        if self.is_broken() || !self.may_redeclare(&name, &decl) {
            return;
        }
        let (raw, system) = written;
        let declaration = Declaration::Entity {
            name: name.clone(),
            decl: decl.clone(),
            raw,
            system,
        };
        self.note_declaration(in_external, declaration);
        self.dtd.declare_entity(name, decl, in_external);
    }

    /// Whether `xmlAddEntity` takes this declaration: one of the five predefined names only counts
    /// when it says what the name means anyway, `&#38;` for `amp` (entities.c:215-256).
    fn may_redeclare(&mut self, name: &str, decl: &EntityDecl) -> bool {
        let c = match name {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => return true,
        };
        let fits = match decl {
            EntityDecl::InternalParameter(_) | EntityDecl::ExternalParameter { .. } => true,
            EntityDecl::InternalGeneral(value) => match value.strip_prefix("&#") {
                Some(number) => match number.strip_prefix('x') {
                    Some(hex) => hex.eq_ignore_ascii_case(&format!("{:02X};", u32::from(c))),
                    None => number == format!("{:02};", u32::from(c)),
                },
                None => matches!(c, '>' | '\'' | '"') && value.chars().eq([c]),
            },
            _ => false,
        };
        if !fits {
            // The tree functions know no place in a file.
            self.flush_ns_rows();
            crate::pipeline::report(&[format!(
                "warning : xmlAddEntity: invalid redeclaration of predefined entity '{name}'"
            )]);
        }
        fits
    }

    /// `xmlStringDecodeEntitiesInt` (parser.c:2605-2800) over the value of an entity: character
    /// and parameter references are replaced, the others stay as they are. False after an error
    /// that leaves the value without a text.
    fn walk_entity_value(
        &mut self,
        out: &mut String,
        raw: &str,
        expanding: &mut Vec<String>,
        depth: usize,
    ) -> Result<bool, Error> {
        if depth > if self.opts.huge { 100 } else { 40 } {
            let msg = "Maximum entity nesting depth exceeded".to_string();
            self.carry_on("ENTITY_LOOP", msg)?;
            return Ok(false);
        }
        let chars: Vec<char> = raw.chars().collect();
        let mut i = 0;
        while let Some(&c) = chars.get(i) {
            if c == '&' && chars.get(i + 1) == Some(&'#') {
                let Some(c) = self.string_charref(&chars, &mut i)? else {
                    return Ok(false);
                };
                out.push(c);
            } else if c == '%' {
                i += 1;
                let Some(name) = self.string_peref(&chars, &mut i)? else {
                    continue;
                };
                let Some(decl) = self.dtd.parameters.get(&name).cloned() else {
                    self.undeclared_parameter_entity(&name);
                    self.dtd.has_perefs = true;
                    continue;
                };
                self.dtd.has_perefs = true;
                let text = self.parameter_text(&decl)?;
                self.charge(text.as_ref().map_or(0, String::len) as u64)?;
                if expanding.contains(&name) {
                    return Err(self.give_up("ENTITY_LOOP", LOOP));
                }
                let Some(text) = text else {
                    return Ok(false);
                };
                expanding.push(name);
                let whole = self.walk_entity_value(out, &text, expanding, depth + 1)?;
                expanding.pop();
                if !whole {
                    return Ok(false);
                }
            } else {
                out.push(c);
                i += 1;
            }
        }
        Ok(true)
    }

    /// The name in a parameter reference behind its `%` (`xmlParseStringPEReference`,
    /// parser.c:8169-8197). `None` was reported.
    fn string_peref(&mut self, chars: &[char], i: &mut usize) -> Result<Option<String>, Error> {
        let Some(name) = Self::scan_name_chars(chars, i) else {
            let msg = "xmlParseStringPEReference: no name".to_string();
            self.carry_on("NAME_REQUIRED", msg)?;
            return Ok(None);
        };
        if chars.get(*i) != Some(&';') {
            let msg = "EntityRef: expecting ';'".to_string();
            self.carry_on("ENTITYREF_SEMICOL_MISSING", msg)?;
            return Ok(None);
        }
        *i += 1;
        Ok(Some(name))
    }

    /// The text a parameter entity has in the value of another one. The one of a file is read
    /// here (`xmlLoadEntityContent`, parser.c:8066-8145). `None` was reported.
    fn parameter_text(&mut self, decl: &EntityDecl) -> Result<Option<String>, Error> {
        let (uri, public) = match decl {
            EntityDecl::ExternalParameter { uri, public } => (uri, public),
            EntityDecl::InternalParameter(value) => return Ok(Some(value.clone())),
            _ => return Ok(None),
        };
        let loaded = match uri {
            Some(uri) => load_resource(Some(uri), public.as_deref(), self.opts.nonet)?,
            None => None,
        };
        let Some((_, text)) = loaded else {
            if uri.is_some() {
                self.warn_not_loaded(uri.as_deref(), public.as_deref());
            }
            let msg = "internal error: xmlLoadEntityContent input error".to_string();
            self.carry_on("INTERNAL_ERROR", msg)?;
            return Ok(None);
        };
        if let Some(c) = text.chars().find(|c| !is_char(*c as u32)) {
            let value = c as usize;
            let msg = format!("xmlLoadEntityContent: invalid char value {value}");
            self.carry_on_named("INVALID_CHAR", msg, None, value)?;
            return Ok(None);
        }
        Ok(Some(text))
    }

    /// An XML Name over a char slice (the [`Parser::parse_name`] rules).
    pub(super) fn scan_name_chars(chars: &[char], i: &mut usize) -> Option<String> {
        if !chars.get(*i).is_some_and(|&c| is_name_start(c)) {
            return None;
        }
        let start = *i;
        *i += 1;
        while chars.get(*i).is_some_and(|&c| is_name_char(c)) {
            *i += 1;
        }
        Some(chars[start..*i].iter().collect())
    }

    /// `xmlParseStringCharRef` (parser.c:2410-2483): the character of the reference at `i`.
    /// `None` was reported.
    fn string_charref(&mut self, chars: &[char], i: &mut usize) -> Result<Option<char>, Error> {
        *i += 2; // '&#'
        let hex = chars.get(*i) == Some(&'x');
        *i += usize::from(hex);
        let radix = if hex { 16 } else { 10 };
        let mut value = 0u32;
        while chars.get(*i) != Some(&';') {
            let Some(digit) = chars.get(*i).and_then(|c| c.to_digit(radix)) else {
                let (code, kind) = if hex {
                    ("INVALID_HEX_CHARREF", "hexadecimal")
                } else {
                    ("INVALID_DEC_CHARREF", "decimal")
                };
                self.carry_on(code, format!("CharRef: invalid {kind} value"))?;
                value = 0;
                break;
            };
            value = (value * radix + digit).min(0x110000);
            *i += 1;
        }
        *i += usize::from(chars.get(*i) == Some(&';'));
        if let Some(c) = char::from_u32(value).filter(|_| is_char(value)) {
            return Ok(Some(c));
        }
        let msg = if value >= 0x110000 {
            "xmlParseStringCharRef: character reference out of bounds".to_string()
        } else {
            format!("xmlParseStringCharRef: invalid xmlChar value {value}")
        };
        self.carry_on_named("INVALID_CHAR", msg, None, value as usize)?;
        Ok(None)
    }
}

impl Parser {
    // -- references ---------------------------------------------------------

    pub(super) fn parse_reference(&mut self) -> Result<(), Error> {
        if self.peek_at(1) == Some('#') {
            let parent = self.current_parent();
            let val = self.parse_charref()?;
            let Some(ch) = char::from_u32(val).filter(|_| val != 0) else {
                return Ok(());
            };
            self.push_parsed_text(parent, ch.to_string())?;
            return Ok(());
        }
        match self.parse_entity_ref_name()? {
            Some(name) => self.expand_content_entity(&name),
            None => Ok(()),
        }
    }

    /// CharRef (xmlParseCharRef, parser.c:2566), called at '&'. Hex uses a
    /// lowercase 'x' only. 0 stands for a bad reference, which was reported.
    pub(super) fn parse_charref(&mut self) -> Result<u32, Error> {
        self.bump(); // '&'
        self.bump(); // '#'
        let hex = self.peek() == Some('x');
        if hex {
            self.bump();
        }
        self.look()?;
        let radix = if hex { 16 } else { 10 };
        let mut val: u32 = 0;
        loop {
            let c = self.peek();
            if c == Some(';') {
                self.bump();
                break;
            }
            let Some(digit) = c.and_then(|c| c.to_digit(radix)) else {
                let (code, kind) = if hex {
                    ("INVALID_HEX_CHARREF", "hexadecimal")
                } else {
                    ("INVALID_DEC_CHARREF", "decimal")
                };
                self.carry_on(code, format!("CharRef: invalid {kind} value"))?;
                val = 0;
                break;
            };
            self.next()?;
            val = (val * radix + digit).min(0x110000);
        }
        if val >= 0x110000 {
            let msg = "xmlParseCharRef: character reference out of bounds".to_string();
            self.carry_on_named("INVALID_CHAR", msg, None, val as usize)?;
        } else if !is_char(val) {
            let msg = format!("xmlParseCharRef: invalid xmlChar value {val}");
            self.carry_on_named("INVALID_CHAR", msg, None, val as usize)?;
        } else {
            return Ok(val);
        }
        Ok(0)
    }

    /// EntityRef ::= '&' Name ';' (xmlParseEntityRef, parser.c:7526). `None` was reported.
    pub(super) fn parse_entity_ref_name(&mut self) -> Result<Option<String>, Error> {
        self.next()?; // '&'
        let Some(name) = self.parse_name_looking()? else {
            let msg = "xmlParseEntityRef: no name".to_string();
            self.carry_on("NAME_REQUIRED", msg)?;
            return Ok(None);
        };
        if self.peek() != Some(';') {
            let msg = "EntityRef: expecting ';'".to_string();
            self.carry_on("ENTITYREF_SEMICOL_MISSING", msg)?;
            return Ok(None);
        }
        self.next()?;
        Ok(Some(name))
    }

    fn refuse_unparsed(&mut self, name: &str) -> Result<(), Error> {
        let msg = format!("Entity reference to unparsed entity {name}");
        self.carry_on_named("UNPARSED_ENTITY", msg, Some(name), 0)
    }

    /// A general entity reference in the content (`xmlParseReference`, parser.c:7072). The five
    /// predefined entities are text, and the others follow in [`Parser::expand_entity`].
    pub(super) fn expand_content_entity(&mut self, name: &str) -> Result<(), Error> {
        if let Some(ch) = predefined_entity(name) {
            // `&amp;` inside a text run merges into the surrounding node.
            self.push_parsed_text(self.current_parent(), ch.to_string())?;
            return Ok(());
        }
        // Cloned so the mutable-borrowed methods below don't fight the match.
        match self.dtd.entities.get(name).cloned() {
            // xmlGetDocEntity searches the general entities only, so the name of a parameter
            // entity is as good as undeclared here.
            None
            | Some(EntityDecl::InternalParameter(_))
            | Some(EntityDecl::ExternalParameter { .. }) => {
                if self.handle_undeclared_entity(name)? {
                    // xmlSAX2Reference (SAX2.c:2499) puts a node for the reference into the
                    // tree. It is invisible to node(), count() and value-of, but the serializer
                    // prints `&name;` and xsl:copy-of copies it.
                    let parent = self.current_parent();
                    let r = self.doc.push_entity_ref(parent, name);
                    self.stamp(r);
                }
                Ok(())
            }
            Some(EntityDecl::ExternalGeneralUnparsed { .. }) => self.refuse_unparsed(name),
            // parser.c:7119: the text of an entity no longer matters after an error.
            _ if self.is_broken() => Ok(()),
            Some(entity) => self.expand_entity(name, entity),
        }
    }
}

/// The five predefined entities, which expand inline and override any
/// declaration (2.11.9 parser.c:7138, `ent->etype ==
/// XML_INTERNAL_PREDEFINED_ENTITY`).
pub(super) fn predefined_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "apos" => '\'',
        "quot" => '"',
        _ => return None,
    })
}
