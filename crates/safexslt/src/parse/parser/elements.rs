//! Elements: start tags, attributes, namespaces and end tags (libxml2 parser.c).

use super::*;

/// Local name, prefix and value of an attribute; the value is missing after a mistake.
type ReadAttribute = (String, Option<String>, Option<String>);

/// An element whose end tag is still to come.
pub(super) struct OpenTag {
    prefix: Option<String>,
    local: String,
    /// Where the `<` of its start tag is.
    start: usize,
    /// How many namespaces were in scope before it.
    ns_mark: usize,
}

/// What can be wrong with an attribute once its start tag is complete.
enum TagFault {
    /// Its prefix has no namespace.
    Unbound,
    /// It is there twice.
    Twice,
    /// It is there under another prefix for this same namespace.
    TwiceIn(String),
}

impl Parser {
    // -- elements -----------------------------------------------------------

    /// An element with all in it.
    pub(super) fn parse_element(&mut self) -> Result<(), Error> {
        match self.start_element()? {
            Some(tag) => self.read_content(vec![tag]),
            None => Ok(()),
        }
    }

    /// The start tag of an element. The answer is `None` when it has no content or was no tag.
    pub(super) fn start_element(&mut self) -> Result<Option<OpenTag>, Error> {
        // XML_PARSE_HUGE (`xsltproc --huge`) removes the cap: 2.11.9
        // pushes the node only `if ((nodeNr > 256) && !HUGE)`
        // (parser-2.11.9.c:1778-1779), so a `--huge` run parses any depth.
        if !self.opts.huge && self.open.len() > MAX_DEPTH {
            let e = self.fail(
                "INTERNAL_ERROR: excessive depth in document",
                format!("Excessive depth in document: {MAX_DEPTH} use XML_PARSE_HUGE option"),
            );
            self.name_last([None, None, None], MAX_DEPTH);
            return Err(e);
        }
        let tag_start = self.pos;
        self.bump(); // '<'
        // libxml2 captures `line = ctxt->input->line` BEFORE it
        // reads the start tag (parser.c:9769) and stores it in `pushTab`, so a
        // tag that spans several lines is blamed for the line of its `<` (probe
        // C7: `<r><a\n  x="1"></b></r>` answers "a line 1"). This is a different
        // value from [`Parser::stamp`] below, which runs after the tag. Only the
        // start tag's error messages read it, so it is computed LAZILY from
        // `tag_start` there ([`Parser::line_at`]) — an eager per-element
        // [`Parser::line`] run existed only to fill it in.
        let Some((prefix, local)) = self.parse_qname()? else {
            let msg = "StartTag: invalid element name".to_string();
            self.carry_on("NAME_REQUIRED", msg)?;
            return Ok(None);
        };
        let mut tag = self.parse_attributes(&prefix, &local)?;
        if !tag.closed {
            // parser.c:10053-10101, `xmlParseElementStart`'s tail.
            // The attribute loop broke (a failed attribute), so the tag still has
            // to close: `/>` and `>` still end it, anything else fatals
            // XML_ERR_GT_REQUIRED "Couldn't find end of Start Tag %s line %d" with
            // `line` the line captured at the `<` (:10021) and `cur` UNCHANGED
            // (:10087-10090, no NEXT1 on that road). The element is never pushed
            // (:10095-10100) and `xmlParseElementStart` returns -1, which
            // `xmlParseContentInternal`'s loop IGNORES (:9893) — so the walk
            // carries on from the same offset and the caller's next iteration
            // breaks on the `</` (nameNr is back to the parent's).
            if self.peek() == Some('/') && self.peek_at(1) == Some('>') {
                self.bump();
                self.bump();
                tag.self_closing = true;
                tag.closed = true;
            } else if self.peek() == Some('>') {
                self.bump();
                tag.closed = true;
            } else {
                if self.context.broken && self.context.entered >= 0 {
                    self.context.entered -= 1;
                }
                self.record(
                    "GT_REQUIRED",
                    format!(
                        "Couldn't find end of Start Tag {local} line {}",
                        self.line_at(tag_start + 1)
                    ),
                    false,
                );
                let line = self.line_at(tag_start + 1);
                self.name_last([Some(local.to_string()), None, None], line as usize);
                return Ok(None);
            }
        }

        let parent = self.current_parent();
        let elem = self.doc.new_element(parent, &local);
        // The start tag has been consumed in full (`parse_attributes`
        // ate the `>` or `/>`), so the line is the one libxml2 stamps in
        // xmlSAX2StartElement (SAX2.c:918-926).
        self.stamp(elem);
        // The tag's namespace declarations: the scratch list is DRAINED into
        // nodes (the Strings move out one by one) and the buffer goes back
        // with its capacity — the next start tag reuses it instead of paying
        // a fresh Vec growth per tag. Each declaration also lands on the
        // parser's in-scope stack (libxml2's `nsTab`), so prefix resolution
        // scans the stack instead of the arena's parent chain; `ns_mark` is
        // where the element's declarations start and where they are truncated
        // back to when the element closes.
        let ns_mark = self.ns_stack.len();
        let mut ns_defs = std::mem::take(&mut self.tag_ns_defs);
        for (pfx, href) in ns_defs.drain(..) {
            let decl = self.doc.add_namespace(elem, &pfx, &href);
            self.stamp(decl);
            self.ns_stack.push((pfx, decl));
        }
        self.tag_ns_defs = ns_defs;
        // DTD default attributes (parser.c:9057-9089 namespace
        // defaults, 9206-9306 plain ones) — after the explicit namespace
        // declarations are in the tree so defaults can see/rebind them. The
        // plain ones land in the tag's scratch attribute list, which the loop
        // below drains into nodes.
        self.apply_dtd_defaults(elem, &prefix, &local);
        match (self.resolve_ns(prefix.as_deref()), &prefix) {
            (Binding::To(decl), _) => self.doc.set_namespace(elem, Some(decl)),
            (Binding::OutOfReach, _) => {
                self.declare_unbound(elem, prefix.as_deref().unwrap_or(""), tag.end);
            }
            // Undefined prefix (parser.c:9631, XML_NS_ERR_UNDEFINED_NAMESPACE
            // — ERROR level): TOLERATED, libxml2 logs to stderr but continues
            // parsing. The node keeps the full qualified name.
            (Binding::Nothing, Some(p)) => {
                self.doc.nodes[elem.node as usize].name = format!("{p}:{local}");
            }
            (Binding::Nothing, None) => {}
        }
        // The cross-prefix redefinition check (parser.c:9613-9626) raises
        // XML_NS_ERR_ATTRIBUTE_REDEFINED — ERROR level, TOLERATED: libxml2 logs
        // it to stderr but keeps parsing, and this parser does not reproduce
        // that stderr line, so there is nothing to bookkeep (an undefined or
        // unprefixed attribute has no URI and never triggers the check anyway,
        // probes 28/29/64/65/66/111). Same local + same prefix is FATAL and
        // parse_attributes already rejected it.
        //
        // The attribute name and value were collected into Strings the loop
        // never reads again — the attribute node is their only home — so they
        // MOVE into it instead of being cloned (one allocation per attribute
        // instead of two). The scratch list is DRAINED (each tuple moves out)
        // and the buffer goes back with its capacity for the next tag.
        let mut atts = std::mem::take(&mut self.tag_atts);
        for (alocal, aprefix, avalue) in atts.drain(..) {
            let aid = self.doc.set_attribute_owned(elem, alocal, Some(avalue));
            // libxml2 never stamps an attribute's own line: it links
            // attributes in `properties` only, so xmlGetLineNoInternal
            // (2.11.9 tree.c:4748) falls through to `node->parent` and answers
            // the ELEMENT's line. Stamping here with the same (still current)
            // line gives the same answer and keeps the reader trivial.
            self.stamp(aid);
            // The default namespace is never the one of an attribute.
            if let Some(p) = aprefix.as_deref() {
                match self.resolve_ns(Some(p)) {
                    Binding::To(decl) => self.doc.set_namespace(aid, Some(decl)),
                    // SAX2.c:2001 looks for it in the tree only, and doesn't say that it is
                    // missing there.
                    Binding::OutOfReach => {}
                    // Undefined attribute prefix (parser.c:9600, ERROR):
                    // TOLERATED, libxml2 logs to stderr but continues parsing.
                    // The name moved into the node, so the full-QName rewrite
                    // takes it back out.
                    Binding::Nothing => {
                        let node = self.doc.get_mut(aid);
                        let local = std::mem::take(&mut node.name);
                        node.name = format!("{p}:{local}");
                    }
                }
            }
            // ID/IDREF registration at tree-build time
            // (SAX2.c:2087-2121) — after the namespace binding is set, like
            // xmlSAX2AttributeNs resolving attr->ns before registering. The
            // name and value are read back off the node: the node's name is
            // exactly the key xmlIsID/xmlIsRef use (the local name when bound,
            // the full "prefix:local" stored above when the prefix is
            // undefined, the local name unprefixed).
            if !self.context.skips_ids {
                self.register_id_ref(elem, aid, Some(tag.end));
            }
        }
        self.tag_atts = atts;

        if tag.self_closing {
            // parser.c:10068-10069 — the empty-element tag pops the
            // declarations it pushed (it never closes by an end tag), so they
            // stay out of scope for its siblings.
            self.ns_stack.truncate(ns_mark);
            return Ok(None);
        }
        self.open.push(elem);
        Ok(Some(OpenTag {
            prefix,
            local,
            start: tag_start,
            ns_mark,
        }))
    }

    /// The end of the element of `tag`, behind its content.
    pub(super) fn end_element(&mut self, tag: OpenTag) -> Result<(), Error> {
        let OpenTag {
            prefix,
            local,
            start: tag_start,
            ns_mark,
        } = tag;
        if self.at_nul() {
            // parser.c:9643-9650: the local name and the line of the start tag's `<`.
            let open_line = self.line_at(tag_start + 1);
            let e = self.fail(
                "TAG_NOT_FINISHED: premature end of data",
                format!("Premature end of data in tag {local} line {open_line}"),
            );
            self.name_last([Some(local), None, None], open_line as usize);
            return Err(e);
        }
        self.parse_end_tag(&prefix, &local, tag_start)?;
        // parser.c:9730-9731 — xmlParseEndTag1 pops the element's
        // declarations (nsPop runs after endElementNs), so they leave the
        // scope for whatever follows the element.
        self.ns_stack.truncate(ns_mark);
        self.open.pop();
        Ok(())
    }

    /// What the prefix of an element or attribute is bound to; `None` is the default namespace.
    /// The element's own declarations are already on the stack when this runs.
    ///
    /// SAX2.c:1545-1547: an empty default declaration (`xmlns=""`) binds nothing, the element
    /// stays in no namespace. The `xml` prefix is always bound to the hidden node.
    fn resolve_ns(&self, prefix: Option<&str>) -> Binding {
        match prefix {
            Some("xml") => Binding::To(self.doc.xml_namespace()),
            prefix => self.binding(prefix.unwrap_or("")),
        }
    }

    /// The declaration node bound to `prefix` in the current scope: libxml2's
    /// `xmlGetNamespace` (parser.c:8748-8763) scans `ctxt->nsTab` from the top
    /// down and returns the first match, so the innermost declaration wins
    /// (rebinding). An empty scope answers None without a scan — the common
    /// case for documents that declare no namespaces at all.
    fn ns_decl_in_scope(&self, prefix: &str) -> Option<crate::tree::NodeId> {
        self.ns_stack
            .iter()
            .skip(self.context.ns_known)
            .rev()
            .find(|(p, _)| p.as_str() == prefix)
            .map(|(_, decl)| *decl)
    }

    /// True if `elem` declares `prefix` on itself (its own ns_defs, not the
    /// ancestors). This is the duplicate check `xmlParserNsPush` makes with
    /// `defAttr=1` (parser.c:1726/1751): a default namespace declaration is
    /// skipped when the element already declares one, but a declaration
    /// inherited from an ancestor is re-bound on the element.
    pub(super) fn elem_declares_ns(&self, elem: crate::tree::NodeId, prefix: &str) -> bool {
        self.doc
            .namespace_declarations(elem)
            .iter()
            .any(|&ns| self.doc.get(ns).name == prefix)
    }

    /// The element's full QName for the `xmlIsID` DTD lookup (valid.c:2360):
    /// `prefix:local` when the element is bound to a *prefixed* namespace,
    /// else the stored name — which is the full name for an undefined prefix
    /// and the local name for a default-namespace or plain element. libxml2
    /// builds it as `elem->ns->prefix != NULL ? xmlBuildQName(elem->name,
    /// elem->ns->prefix) : elem->name`; our default-namespace node has the
    /// empty prefix, standing in for libxml2's NULL.
    pub(super) fn full_element_name(&self, elem: crate::tree::NodeId) -> String {
        let node = self.doc.get(elem);
        match node.ns {
            Some(ns) => {
                let ns_name = &self.doc.get(ns).name;
                if ns_name.is_empty() {
                    node.name.clone()
                } else {
                    format!("{ns_name}:{}", node.name)
                }
            }
            None => node.name.clone(),
        }
    }
}

impl Parser {
    /// Parse the attribute list of a start tag (parser.c:8864-9052), classifying
    /// namespace declarations and enforcing the duplicate-declaration and
    /// whitespace-separation rules. `eprefix`/`elocal` are the start tag's
    /// element QName, needed for the `attsSpecial` lookup that decides whether
    /// attribute values are space-normalized (parser.c:8589).
    pub(super) fn parse_attributes(
        &mut self,
        eprefix: &Option<String>,
        elocal: &str,
    ) -> Result<TagInfo, Error> {
        // The scratch lists are REUSED across tags: clearing them here is
        // what makes a tag that abandoned its list early (the GT_REQUIRED
        // road in `parse_element`) safe — the next tag never sees its
        // leftovers — and the buffers keep the capacity they grew to.
        self.tag_atts.clear();
        self.tag_ns_defs.clear();
        self.tag_ns_seen.clear();
        self.skip_blanks();
        loop {
            self.look()?;
            if self.peek() == Some('>') {
                let close_pos = self.pos;
                self.check_start_tag_ns(eprefix, elocal, close_pos)?;
                self.bump();
                return Ok(TagInfo {
                    self_closing: false,
                    closed: true,
                    end: close_pos,
                });
            }
            if self.peek() == Some('/') && self.peek_at(1) == Some('>') {
                let close_pos = self.pos;
                self.check_start_tag_ns(eprefix, elocal, close_pos)?;
                self.bump();
                self.bump();
                return Ok(TagInfo {
                    self_closing: true,
                    closed: true,
                    end: close_pos,
                });
            }
            if !self.peek().is_some_and(is_byte_char) {
                // parser.c:9291-9293: the end of the file or a character XML forbids ends
                // the loop, and the caller reports the tag that has no end.
                let close_pos = self.pos;
                self.check_start_tag_ns(eprefix, elocal, close_pos)?;
                return Ok(TagInfo {
                    self_closing: false,
                    closed: false,
                    end: close_pos,
                });
            }
            let Some((local, prefix, value)) = self.parse_one_attribute(eprefix, elocal)? else {
                // parser.c:9302-9306: `xmlParseAttribute2`
                // returned NULL, so libxml2 fatals XML_ERR_INTERNAL_ERROR and
                // BREAKS out of the attribute loop WITHOUT consuming the `>`.
                // The block carries the `xmlFatalErr(code, info)` road's blank
                // row, and the tag is left open for [`Parser::parse_element`].
                self.record(
                    "INTERNAL_ERROR",
                    "internal error: xmlParseStartTag: problem parsing attributes".to_string(),
                    true,
                );
                // parser.c:9302-9306 BREAKS out of the loop, so the check loops
                // below still run over what was collected — at the same offset.
                let close_pos = self.pos;
                self.check_start_tag_ns(eprefix, elocal, close_pos)?;
                return Ok(TagInfo {
                    self_closing: false,
                    closed: false,
                    end: close_pos,
                });
            };
            let is_default = prefix.is_none() && local == "xmlns";
            let is_prefixed = prefix.as_deref() == Some("xmlns");
            if let Some(value) = value {
                if is_default || is_prefixed {
                    self.declare_namespace(if is_default { "" } else { &local }, value)?;
                } else {
                    self.tag_atts.push((local, prefix, value));
                }
            }
            // next_attr: attributes must be whitespace-separated.
            self.look()?;
            if self.peek() == Some('>')
                || (self.peek() == Some('/') && self.peek_at(1) == Some('>'))
            {
                continue;
            }
            if self.skip_blanks() == 0 {
                self.carry_on("attributes", "attributes construct error".to_string())?;
                self.check_start_tag_ns(eprefix, elocal, self.pos)?;
                return Ok(TagInfo {
                    self_closing: false,
                    closed: false,
                    end: self.pos,
                });
            }
        }
    }

    /// Take over one namespace declaration of a start tag; `prefix` is empty for the default one.
    /// Only a second one for the same prefix is fatal (parser.c:9311-9431).
    fn declare_namespace(&mut self, prefix: &str, uri: String) -> Result<(), Error> {
        const REUSED: &str = "reuse of the xmlns namespace name is forbidden";
        let shown = match prefix {
            "" => "xmlns".to_string(),
            p => format!("xmlns:{p}"),
        };
        let mut problem = None;
        if prefix.is_empty() {
            if !uri.is_empty() {
                self.check_namespace_uri(&shown, None, &uri);
                if uri == XML_NS_URI {
                    problem = Some("xml namespace URI cannot be the default namespace".to_string());
                } else if uri == XMLNS_NS_URI {
                    problem = Some(REUSED.to_string());
                }
            }
        } else if prefix == "xml" {
            if uri == XML_NS_URI {
                return Ok(());
            }
            problem = Some("xml namespace prefix mapped to wrong URI".to_string());
        } else if uri == XML_NS_URI {
            problem = Some("xml namespace URI mapped to wrong prefix".to_string());
        } else if prefix == "xmlns" {
            problem = Some("redefinition of the xmlns prefix is forbidden".to_string());
        } else if uri == XMLNS_NS_URI {
            problem = Some(REUSED.to_string());
        } else if uri.is_empty() {
            problem = Some(format!("{shown}: Empty XML namespace is not allowed"));
        } else {
            self.check_namespace_uri(&shown, Some(prefix), &uri);
        }
        if let Some(msg) = problem {
            let name = uri.is_empty().then_some(prefix).filter(|p| *p != "xml");
            self.note(
                "namespace error",
                "NS_ERR_XML_NAMESPACE",
                msg,
                [name, None, None],
            );
            return Ok(());
        }
        if self.tag_ns_seen.iter().any(|seen| seen == prefix) {
            self.carry_on(
                "ATTRIBUTE_REDEFINED",
                format!("Attribute {shown} redefined"),
            )?;
            let local = (!prefix.is_empty()).then(|| prefix.to_string());
            self.name_last([Some("xmlns".to_string()), local, None], 0);
            return Ok(());
        }
        self.tag_ns_seen.push(prefix.to_string());
        self.tag_ns_defs.push((prefix.to_string(), uri));
        Ok(())
    }

    /// Complain about a namespace name that is no URI, or, for the default namespace, a
    /// relative one. Neither keeps it from being used.
    fn check_namespace_uri(&mut self, shown: &str, prefix: Option<&str>, uri: &str) {
        if !uri_reference_is_valid(uri) {
            let msg = format!("{shown}: '{uri}' is not a valid URI");
            self.note(
                "namespace error",
                "WAR_NS_URI",
                msg,
                [prefix.or(Some(uri)), None, None],
            );
            if let Some(p) = prefix {
                self.name_last([Some(p.to_string()), Some(uri.to_string()), None], 0);
            }
        } else if prefix.is_none() && !uri_has_scheme(uri) {
            let msg = format!("{shown}: URI {uri} is not absolute");
            self.note(
                "namespace warning",
                "WAR_NS_URI_RELATIVE",
                msg,
                [Some(uri), None, None],
            );
        }
    }

    /// libxml2's checks at the end of a start tag, all at ONE offset: undefined prefixes and
    /// attributes that are there twice.
    ///
    /// parser.c:9591-9622 walks the collected attributes FIRST and raises
    /// `xmlNsErr(XML_NS_ERR_UNDEFINED_NAMESPACE, "Namespace prefix %s for %s on %s is not
    /// defined\n", atts[i+1], atts[i], localname)` (:9600) — note the extra `for %s` the attribute
    /// road carries. :9629-9634 then checks the element's own prefix with `"Namespace prefix %s on
    /// %s is not defined\n"` (:9631). Probed P3 (two undefined attribute prefixes answer TWO blocks
    /// in DOCUMENT order, c before a) and P4 (`<p:r a:b="1"/>` answers the ATTRIBUTE block first,
    /// then the element's).
    ///
    /// `xmlGetNamespace` sees the tag's OWN declarations as well as the
    /// ancestors' (probe P10 `<r xmlns:a="u"><a:b/></r>` is clean, and N8's
    /// `<xsl:stylesheet>` without `xmlns:xsl` blames BOTH `stylesheet` and
    /// `template`), so a prefix counts as bound when it is in `ns_defs` or on an
    /// ancestor; `xml` is always bound (:9629's `xmlGetNamespace` resolves it).
    pub(super) fn check_start_tag_ns(
        &mut self,
        eprefix: &Option<String>,
        elocal: &str,
        pos: usize,
    ) -> Result<(), Error> {
        // The tag's collected lists are the Parser scratch ones. Reading them
        // under an immutable borrow while the recorder needs &mut self means
        // the raising pairs are collected FIRST: a clean input leaves the
        // buffer empty (an undefined prefix is the only road that pushes), so
        // the per-tag cost is unchanged, and each raising pair carries the
        // message's own String copies. The ancestors' declarations are on the
        // stack (the tag's own are not yet — they land when the element is
        // built), so `ns_prefix_bound` pairs the scratch list with a stack scan.
        let mut raising: Vec<(String, Option<String>, TagFault)> = Vec::new();
        let from_dtd = self.dtd_default_attributes(eprefix, elocal);
        let is_bound = |prefix: &str| {
            let declares = |(name, p): &(String, Option<String>)| {
                p.as_deref() == Some("xmlns") && name == prefix
            };
            self.ns_prefix_bound(&self.tag_ns_defs, prefix) || from_dtd.iter().any(declares)
        };
        for (i, (alocal, aprefix, _)) in self.tag_atts.iter().enumerate() {
            let mut raise =
                |fault| raising.push((alocal.clone(), aprefix.as_ref().cloned(), fault));
            if let Some(p) = aprefix {
                if !is_bound(p) {
                    raise(TagFault::Unbound);
                }
            }
            // parser.c:9606-9620: the first earlier attribute with the same name decides.
            for (_, earlier, _) in self.tag_atts[..i].iter().filter(|(l, _, _)| l == alocal) {
                if earlier == aprefix {
                    raise(TagFault::Twice);
                    break;
                }
                let uri = aprefix.as_deref().and_then(|p| self.bound_uri(p));
                if let Some(uri) = uri {
                    if earlier.as_deref().and_then(|p| self.bound_uri(p)) == Some(uri) {
                        let uri = uri.to_string();
                        raise(TagFault::TwiceIn(uri));
                        break;
                    }
                }
            }
        }
        // The defaults of the DTD stand behind the attributes of the tag (parser.c:9552-9585).
        for (name, prefix) in &from_dtd {
            let given = |(l, p, _): &(String, Option<String>, String)| l == name && p == prefix;
            let plain = prefix
                .as_deref()
                .is_none_or(|p| p == "xmlns" || is_bound(p));
            if !plain && !self.tag_atts.iter().any(given) {
                raising.push((name.clone(), prefix.clone(), TagFault::Unbound));
            }
        }
        let element_bound = eprefix.as_deref().is_none_or(is_bound);
        for (alocal, aprefix, fault) in raising {
            match (fault, aprefix) {
                (TagFault::Unbound, Some(p)) => self.record_ns(
                    pos,
                    "NS_ERR_UNDEFINED_NAMESPACE",
                    format!("Namespace prefix {p} for {alocal} on {elocal} is not defined"),
                    [Some(p), Some(alocal), Some(elocal.to_string())],
                ),
                (TagFault::TwiceIn(uri), _) => self.record_ns(
                    pos,
                    "NS_ERR_ATTRIBUTE_REDEFINED",
                    format!("Namespaced Attribute {alocal} in '{uri}' redefined"),
                    [Some(alocal), Some(uri), None],
                ),
                (_, Some(p)) => {
                    let msg = format!("Attribute {p}:{alocal} redefined");
                    self.carry_on("ATTRIBUTE_REDEFINED", msg)?;
                    self.name_last([Some(p), Some(alocal), None], 0);
                }
                (_, None) => {
                    let msg = format!("Attribute {alocal} redefined");
                    self.carry_on_named("ATTRIBUTE_REDEFINED", msg, Some(&alocal), 0)?;
                }
            }
        }
        if let Some(p) = eprefix {
            if !element_bound {
                self.record_ns(
                    pos,
                    "NS_ERR_UNDEFINED_NAMESPACE",
                    format!("Namespace prefix {p} on {elocal} is not defined"),
                    [Some(p.clone()), Some(elocal.to_string()), None],
                );
            }
        }
        Ok(())
    }

    /// The names of the attributes that the DTD gives an element.
    fn dtd_default_attributes(
        &self,
        eprefix: &Option<String>,
        elocal: &str,
    ) -> Vec<(String, Option<String>)> {
        let of_this = |raw: &str| {
            let (local, prefix) = split_qname3(raw);
            local == elocal && prefix == *eprefix
        };
        let defaults = self.dtd.defaults.iter();
        defaults
            .filter(|(elem, _, _)| of_this(elem))
            .map(|(_, attr, _)| split_qname3(attr))
            .collect()
    }

    /// The namespace a prefix of the start tag stands for (`xmlGetNamespace`).
    fn bound_uri(&self, prefix: &str) -> Option<&str> {
        if prefix == "xml" {
            return Some(XML_NS_URI);
        }
        match self.tag_ns_defs.iter().find(|(key, _)| key == prefix) {
            Some((_, uri)) => Some(uri),
            None => self
                .doc
                .get(self.ns_decl_in_scope(prefix)?)
                .value
                .as_deref(),
        }
    }

    /// Is `prefix` bound where libxml2's `xmlGetNamespace` would look at the
    /// moment `xmlParseStartTag2` checks it (parser.c:9629): the tag's own
    /// declarations (`own`, in document order — they are not on the stack yet
    /// at check time) plus every ancestor's (the stack holds exactly those).
    /// The `xml` prefix is the hidden namespace and is always bound
    /// (parser.c:1751 / :9629).
    pub(super) fn ns_prefix_bound(&self, own: &[(String, String)], prefix: &str) -> bool {
        prefix == "xml"
            || own.iter().any(|(key, _)| key == prefix)
            || self.ns_decl_in_scope(prefix).is_some()
    }

    /// One start-tag attribute. `None` means libxml2 fatals INSIDE
    /// [`Parser::parse_attribute_value`] and `xmlParseAttribute2` hands back
    /// NULL (parser.c:9130-9134 / 9155-9157), so the caller BREAKS out of the
    /// attribute loop. Without a value there is only a name.
    pub(super) fn parse_one_attribute(
        &mut self,
        eprefix: &Option<String>,
        elocal: &str,
    ) -> Result<Option<ReadAttribute>, Error> {
        let (prefix, local) = match self.parse_qname()? {
            Some(q) => q,
            // parser.c:9130-9134 — `xmlParseQName` returned NULL: XML_ERR_NAME_REQUIRED
            // with the message-table text, and `xmlParseAttribute2` hands back NULL.
            None => {
                self.record(
                    "NAME_REQUIRED",
                    "error parsing attribute name".to_string(),
                    false,
                );
                return Ok(None);
            }
        };
        self.skip_blanks();
        if self.peek() != Some('=') {
            let msg = format!("Specification mandates value for attribute {local}");
            self.carry_on_named("ATTRIBUTE_WITHOUT_VALUE", msg, Some(&local), 0)?;
            return Ok(Some((local, prefix, None)));
        }
        self.next()?;
        self.skip_blanks();
        // parser.c:8589: the declared attribute type decides whether the value
        // is space-normalized while it is read (xmlParseAttValueInternal's
        // `normalize`, parser.c:4065). Every attribute is looked up, including
        // namespace declarations.
        let normalize = self
            .special_attr_type(eprefix, elocal, &prefix, &local)
            .is_some();
        match self.parse_att_value(normalize, AttrRefCtx::StartTag)? {
            Some(mut value) => {
                // Again, because references may have brought more spaces (parser.c:9164-9180).
                let outer = value.starts_with(' ') || value.ends_with(' ');
                if normalize && (outer || value.contains("  ")) {
                    let words: Vec<&str> = value.split(' ').filter(|w| !w.is_empty()).collect();
                    value = words.join(" ");
                }
                if prefix.as_deref() == Some("xml") && local == "space" {
                    self.check_space_value(&value);
                }
                Ok(Some((local, prefix, Some(value))))
            }
            None => Ok(None),
        }
    }

    /// The warning about a value of `xml:space` that means nothing (parser.c:9201-9211).
    fn check_space_value(&mut self, value: &str) {
        if value != "default" && value != "preserve" {
            let msg = format!(
                "Invalid value \"{value}\" for xml:space : \"default\" or \"preserve\" expected"
            );
            self.note(
                "parser warning",
                "WAR_SPACE_VALUE",
                msg,
                [Some(value), None, None],
            );
        }
    }
}

impl Parser {
    /// AttValue (xmlParseAttValueInternal, parser.c:4055). Literal tab/LF/CR
    /// become spaces (CRLF → one space); character references are inserted
    /// verbatim (never re-normalized). `normalize` (a non-CDATA attribute type
    /// declared in the DTD, parser.c:4065) additionally discards leading and
    /// trailing spaces and collapses runs of spaces — tracked with `in_space`
    /// exactly like libxml2's `inSpace`: a space is kept only when the previous
    /// significant character was not whitespace, and one trailing space is
    /// dropped at the end (parser.c:4259-4273).
    /// `None` = libxml2 fatals XML_ERR_ATTRIBUTE_NOT_STARTED here
    /// (parser.c:8968-8971) and the attribute is dropped; the caller breaks out
    /// of the start tag's attribute loop.
    ///
    /// `ctx` tells the value of a start tag from a default in the DTD (parser.c:5676), which
    /// has no place in the tree for a reference to an entity nobody declared.
    pub(super) fn parse_att_value(
        &mut self,
        normalize: bool,
        ctx: AttrRefCtx,
    ) -> Result<Option<String>, Error> {
        self.look()?;
        let quote = match self.peek() {
            Some(c) if c == '"' || c == '\'' => c,
            _ => {
                self.record(
                    "ATTRIBUTE_NOT_STARTED",
                    "AttValue: \" or ' expected".to_string(),
                    false,
                );
                return Ok(None);
            }
        };
        self.bump();
        // Fast path: scan ahead to the first character the loop below would
        // treat specially (the closing quote, '&', '<', whitespace or a
        // control character). When that character IS the closing quote the
        // whole value is pure: every character would be pushed verbatim
        // (u >= 0x80, or u > 0x20 and not '<'), no whitespace ever reaches
        // `in_space`, so normalize can neither drop nor collapse anything —
        // the answer is the same string, but with ONE exactly-sized
        // allocation instead of the loop's per-character pushes and doubling
        // growth (a 21-byte value costs three allocations there).
        let scan = self.pos;
        // libxml2 reads a value with anything else in it character by character (parser.c:8940).
        let slowly = self.is_cut() && {
            let special = |c: &&char| {
                **c == quote || !matches!(**c, ' '..='\x7f') || matches!(**c, '&' | '<')
            };
            self.input[scan..].iter().find(special) != Some(&quote)
        };
        if let Some(k) = self.input[scan..self.limit]
            .iter()
            .position(|&c| c == quote || c == '&' || c == '<' || is_blank(c) || !is_char(c as u32))
        {
            if self.input[scan + k] == quote && !slowly && k * 4 <= crate::parse::TEXT_MAX {
                let mut buf = String::with_capacity(k);
                buf.extend(self.input[scan..scan + k].iter().copied());
                self.pos = scan + k + 1;
                return Ok(Some(buf));
            }
        }
        let mut out = String::new();
        let mut in_space = true;
        let too_much = self.too_much_at(self.pos);
        loop {
            if self.pos >= too_much {
                return Err(self.too_much());
            }
            if out.len() > self.accum_limit() {
                // parser.c:4236-4240.
                let msg = "AttValue length too long".to_string();
                self.carry_on("ATTRIBUTE_NOT_FINISHED", msg)?;
                return Err(self.stop_early("NO_MEMORY", "Memory allocation failed"));
            }
            if slowly {
                self.look()?;
            }
            // parser.c:4104-4115: the value ends here in any case and is taken as it is.
            let problem = match self.peek() {
                None => ("ATTRIBUTE_NOT_FINISHED", "AttValue: ' expected"),
                Some('<') => (
                    "LT_IN_ATTRIBUTE",
                    "Unescaped '<' not allowed in attributes values",
                ),
                Some('\0') => ("ATTRIBUTE_NOT_FINISHED", "AttValue: ' expected"),
                Some(c) if !is_char(c as u32) => {
                    ("INVALID_CHAR", "invalid character in attribute value")
                }
                Some(_) => ("", ""),
            };
            let Some(c) = self.peek().filter(|_| problem.0.is_empty()) else {
                if let Some(c) = self.peek() {
                    self.report_char(c);
                }
                self.carry_on(problem.0, problem.1.to_string())?;
                break;
            };
            if c == quote {
                self.bump();
                break;
            }
            if c == '&' {
                if self.peek_at(1) == Some('#') {
                    let val = self.parse_charref()?;
                    if val == 0x20 {
                        // parser.c:4190-4195: a space charref follows the
                        // same inSpace rules as a literal space.
                        if !(normalize && in_space) {
                            out.push(' ');
                        }
                        in_space = true;
                    } else if let Some(ch) = char::from_u32(val).filter(|_| val != 0) {
                        out.push(ch);
                        in_space = false;
                    }
                } else {
                    // a declared general entity expands here too
                    // (NOENT), recursively and loop-guarded — the same routine
                    // the DTD attribute values use. The expanded content is
                    // inserted verbatim and counts as significant, so the next
                    // literal space is kept (parser.c:4222-4232).
                    let Some(name) = self.parse_entity_ref_name()? else {
                        continue;
                    };
                    let mut expanding: Vec<String> = Vec::new();
                    // Start-tag attribute value: the tolerated branch raises
                    // sax->reference → an ENTITY_REF node in the parent (or
                    // nowhere for the root element).
                    let from = out.len();
                    self.expand_entity_into(&mut out, &name, &mut expanding, 0, ctx)?;
                    // parser.c:3996-4001: also a character that a reference in the entity's
                    // declaration stood for.
                    if out[from..].contains(['\t', '\n', '\r']) {
                        let blank = out[from..].replace(['\t', '\n', '\r'], " ");
                        out.replace_range(from.., &blank);
                    }
                    in_space = false;
                }
                continue;
            }
            let u = c as u32;
            if u > 0x20 {
                out.push(c);
                in_space = false;
                self.bump();
            } else {
                // Whitespace: space, tab, LF, CR (parser.c:4143-4168). The
                // character becomes one space (tab/LF/CR are converted, 0x20
                // is kept) unless it leads or collapses into a run — then it
                // is discarded (normalize && in_space, parser.c:4145-4151).
                if !(normalize && in_space) {
                    out.push(' ');
                }
                in_space = true;
                if c == '\r' && self.peek_at(1) == Some('\n') {
                    self.bump();
                }
                self.bump();
            }
        }
        // parser.c:4259-4273: drop one trailing space. With the inSpace rules
        // above, `in_space && !out.is_empty()` implies `out` ends with ' '.
        if normalize && in_space && !out.is_empty() {
            out.pop();
        }
        Ok(Some(out))
    }

    /// Close one element. `local` is the start tag's LOCAL name (`ctxt->name`,
    /// what libxml2 pushed), and `tag_start` is the start tag's `<` offset —
    /// `tag->line` is the line captured THERE, BEFORE the attributes were read
    /// (parser.c:9769), and the mismatch message computes it lazily via
    /// [`Parser::line_at`] (the eager per-element run existed only for it).
    ///
    /// The C's order (parser.c:9426-9451) is name → SKIP_BLANKS →
    /// the `>` check → NEXT1 → the name compare, so the mismatch is raised with
    /// `cur` one past the `>`. That is why the `>` check has to come first here.
    ///
    /// NEITHER raise aborts the parse. `xmlFatalErrMsg` only sets
    /// `wellFormed = 0`, `xmlParseEndTag2` returns and the caller's content loop
    /// keeps going, so the NEXT end tag is compared against the NEXT open element
    /// and raises its own block (probe R1: three blocks; R3: `expected '>'` and
    /// then the mismatch, both at the same column). Both sites RECORD and return
    /// `Ok`; [`Parser::parse_document`] turns the first one into the failure.
    pub(super) fn parse_end_tag(
        &mut self,
        prefix: &Option<String>,
        local: &str,
        tag_start: usize,
    ) -> Result<(), Error> {
        self.look()?;
        // '</'
        self.bump();
        self.bump();
        self.look()?;
        let name_start = self.pos;
        // The QName road raises ONLY when the START tag had a prefix (parser.c:8872,
        // `xmlParseNameAndCompare` otherwise). Probed E3 vs E6. libxml2's FAST PATH
        // (xmlParseQNameAndCompare, parser.c:8878-8896): with a prefixed START tag the end tag's
        // raw text is compared against `prefix:local` WITHOUT calling xmlParseQName, so a malformed
        // QName that repeats the start tag EXACTLY raises NO `Failed to parse QName` block (probe
        // S2 `<r><a:b:c></a:b:c></r>`); only a fast-path MISS falls through to xmlParseQName
        // (:8900), where the block is raised. Probed S1-S7.
        let same = self.end_tag_fast_match(prefix.as_deref(), local, name_start);
        let parsed = if same {
            None
        } else {
            self.parse_qname_road(prefix.is_some())?
        };
        let name_end = self.pos;
        self.look()?;
        self.skip_blanks();
        // parser.c:9434-9437 — the `>` check RAISES and then FALLS THROUGH to the
        // name compare (no `NEXT1` on that road), so `cur` stays on the character
        // that is not a `>` (probe R3: both blocks sit at column 10).
        if self.peek() != Some('>') {
            self.fail("GT_REQUIRED", "expected '>'".to_string());
        } else {
            self.bump(); // NEXT1 — `cur` is now where the compare raises.
        }
        // [ WFC: Element Type Match ] — parser.c:9440-9451.
        let matched = match &parsed {
            _ if same => true,
            Some((eprefix, elocal)) => eprefix.as_deref() == prefix.as_deref() && elocal == local,
            None => false,
        };
        if matched {
            return Ok(());
        }
        // The name the message reports: parser.c:3359 (`xmlParseNameAndCompare`,
        // taken when the START tag had no prefix) hands back the RAW Nmtoken, so
        // `<a></a:b>` reports "a:b"; parser.c:8541
        // (`xmlParseQNameAndCompare`) hands back the LOCAL name, so
        // `<p:a></p:b>` reports "b"; and when neither parses the C
        // substitutes "unparsable" (parser.c:9446, probe B6 `<a></>`).
        let reported = match parsed {
            None => "unparsable".to_string(),
            Some((_, _)) if prefix.is_none() => {
                self.input[name_start..name_end].iter().collect::<String>()
            }
            Some((_, elocal)) => elocal,
        };
        self.fail(
            "TAG_NAME_MISMATCH",
            format!(
                "Opening and ending tag mismatch: {local} line {} and {reported}",
                self.line_at(tag_start + 1)
            ),
        );
        let line = self.line_at(tag_start + 1);
        self.name_last(
            [Some(local.to_string()), Some(reported), None],
            line as usize,
        );
        Ok(())
    }

    /// libxml2's end-tag FAST PATH (`xmlParseQNameAndCompare`, parser.c:8878-8896). When the START
    /// tag had a prefix, the end tag's raw text is compared — character by character — against
    /// `prefix ':' local`; on an exact match followed by `>` or a blank, the compare returns
    /// success WITHOUT calling `xmlParseQName`, so a malformed QName that repeats the start tag's
    /// `prefix:local` raises NO `Failed to parse QName` block. On success this consumes
    /// `prefix:local` — leaving `self.pos` on the `>` or blank, exactly the C's `ctxt->input->cur =
    /// in` (:8892-8893) — and returns true; on a miss it returns false and the caller falls through
    /// to `xmlParseQName` (:8900), which is where the block is raised. Only reached when the START
    /// tag had a prefix (`prefix == NULL` takes `xmlParseNameAndCompare`, parser.c:8873).
    pub(super) fn end_tag_fast_match(
        &mut self,
        prefix: Option<&str>,
        local: &str,
        name_start: usize,
    ) -> bool {
        let Some(p) = prefix else {
            return false;
        };
        let mut cur = name_start;
        for pc in p.chars() {
            if self.input.get(cur).copied() != Some(pc) {
                return false;
            }
            cur += 1;
        }
        if self.input.get(cur).copied() != Some(':') {
            return false;
        }
        cur += 1;
        for lc in local.chars() {
            if self.input.get(cur).copied() != Some(lc) {
                return false;
            }
            cur += 1;
        }
        // parser.c:8890 — the char after `prefix:local` must be `>` or a blank.
        match self.input.get(cur).copied() {
            Some(c) if c == '>' || is_blank(c) => {}
            _ => return false,
        }
        self.pos = cur;
        true
    }
}
