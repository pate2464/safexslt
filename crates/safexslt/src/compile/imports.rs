//! `xsl:import` and `xsl:include`: loading, cycle checks, and folding included stylesheets into the including one (imports.c, xslt.c).

use super::*;

/// Rebase one local NodeId into the merged arena. Every parsed
/// document carries DocId 0, so the offset alone separates the styles; the
/// hidden `xml` namespace node (ALWAYS at local index [`XML_NS_INDEX`] —
/// `Document::with_doc` creates it eagerly) is the exception: references to it
/// map to the PRINCIPAL's index 1, so `xml:`-prefixed bindings keep their
/// identity (`ns == doc.xml_ns` comparisons, `namespace_uri`). Its absorbed
/// copy at offset+1 is an orphan nothing points at — `document_order` walks
/// from the principal root and never reaches it.
pub(super) fn rebased_id(id: NodeId, offset: u32) -> NodeId {
    if id.node == XML_NS_INDEX {
        NodeId::primary(XML_NS_INDEX)
    } else {
        NodeId::primary(offset + id.node)
    }
}

/// Rebase one sibling link (an arena index, [`crate::tree::NO_SIB`] = none)
/// into the merged arena. The sentinel passes through — adding the offset to
/// it would overflow.
pub(super) fn rebased_sib(i: u32, offset: u32) -> u32 {
    if i == crate::tree::NO_SIB {
        crate::tree::NO_SIB
    } else {
        rebased_id(NodeId::primary(i), offset).node
    }
}

/// Clone one node into the merged arena with every NodeId reference
/// rebased (parent / children / attrs / ns_defs / ns).
pub(super) fn rebased_node(n: &Node, offset: u32) -> Node {
    Node {
        kind: n.kind,
        name: n.name.clone(),
        value: n.value.clone(),
        parent: n.parent.map(|p| rebased_id(p, offset)),
        children: n.children.iter().map(|&c| rebased_id(c, offset)).collect(),
        attrs: n.attrs.iter().map(|&a| rebased_id(a, offset)).collect(),
        ns_defs: n.ns_defs.iter().map(|&d| rebased_id(d, offset)).collect(),
        ns: n.ns.map(|s| rebased_id(s, offset)),
        noenc: n.noenc,
        cdata: n.cdata,
        interned: n.interned,
        line: n.line,
        // The sibling links are arena indices — rebase them like the
        // children they point between.
        sib_next: rebased_sib(n.sib_next, offset),
        sib_prev: rebased_sib(n.sib_prev, offset),
    }
}

/// Rebase one node's stored NodeIds IN PLACE, leaving its `name` and `value`
/// strings where they are. Used by the arena merge on a style whose document is
/// uniquely owned: the strings can then be MOVED into the merged arena instead
/// of cloned, which is one less allocation per node over a whole closure.
pub(super) fn rebase_node_in_place(n: &mut Node, offset: u32) {
    n.parent = n.parent.map(|p| rebased_id(p, offset));
    for c in n.children.iter_mut() {
        *c = rebased_id(*c, offset);
    }
    for a in n.attrs.iter_mut() {
        *a = rebased_id(*a, offset);
    }
    for d in n.ns_defs.iter_mut() {
        *d = rebased_id(*d, offset);
    }
    n.ns = n.ns.map(|s| rebased_id(s, offset));
    n.sib_next = rebased_sib(n.sib_next, offset);
    n.sib_prev = rebased_sib(n.sib_prev, offset);
}

/// Rebase every NodeId a style STORES — root, top-level entries,
/// template elements, global/param declaration nodes, key instruction nodes —
/// into the merged arena, and those that the registry's compiled patterns
/// name. The id/refs tables are
/// never consulted for a stylesheet (XPath's `id()` runs on the input tree),
/// so nothing else needs moving.
pub(super) fn rebase_style(style: &mut Stylesheet, offset: u32) {
    style.root = rebased_id(style.root, offset);
    for entry in style.top_level.iter_mut() {
        entry.1 = rebased_id(entry.1, offset);
    }
    for t in style.registry.templates.iter_mut() {
        t.elem = rebased_id(t.elem, offset);
    }
    for pattern in style.registry.patterns_mut() {
        pattern.node = rebased_id(pattern.node, offset);
    }
    for g in style.globals.iter_mut() {
        g.node = rebased_id(g.node, offset);
    }
    for k in style.keys.iter_mut() {
        k.inst = rebased_id(k.inst, offset);
    }
    for d in style.func_defs.iter_mut() {
        d.node = rebased_id(d.node, offset);
        d.content = d.content.map(|c| rebased_id(c, offset));
    }
}

/// The accumulated fold of one or more (possibly nested) included
/// stylesheets into the principal ([`Stylesheet::merge_includes_into_principal`]).
///
/// TEMPLATES are NOT accumulated here — the registration order is the
/// MERGED document order (the principal's own templates interleaved with the
/// included ones at each `xsl:include` element's position), computed by
/// [`Stylesheet::merged_template_order`].
///
/// GLOBALS are NOT accumulated here either — libxslt registers an
/// included root's `xsl:param`/`xsl:variable` in the PARENT's
/// `style->variables` at the include element's DOCUMENT-ORDER position
/// (imports.c:265 → xsltParseStylesheetTop), so they are spliced in at that
/// position by [`Stylesheet::splice_include_globals`], not appended at the end.
#[derive(Default)]
pub(super) struct IncludeFold {
    pub(super) keys: Vec<KeyDef>,
    pub(super) exclude_ns: Vec<String>,
    pub(super) ext_prefixes: Vec<String>,
    /// The included roots' `func:function` definitions. An include is
    /// parsed INTO the principal (imports.c:265), so its top-level
    /// `func:function` elements register in the SAME stylesheet-level hash —
    /// accumulated here and folded with first-wins dedup.
    pub(super) func_defs: Vec<FuncDef>,
}

impl Stylesheet {
    /// Attach every nested include's OWN imports to the principal's
    /// import chain (and fold their gathered namespaces). libxslt parses each
    /// included root through the PARENT style (`xsltParseStylesheetProcess`,
    /// imports.c:265 → `xsltParseStylesheetTop`), so an included document's
    /// `xsl:import` elements run `xsltParseStylesheetImport` against the
    /// PRINCIPAL (imports.c:116) — the imported document attaches to the
    /// principal's `imports` list, NOT to the include's. Precedence: libxslt
    /// PREPENDS at attachment time (imports.c:173-174), so a later attachment
    /// has HIGHER precedence; we append in processing order (principal's own
    /// imports first, then each include's, depth-first pre-order — an include's
    /// imports attach before its own nested includes') and `import_chain`
    /// reverses the document-order vector, reproducing the prepend semantics.
    ///
    /// The namespaces fold too (first-wins): libxslt's xpathCtxt nsHash is the
    /// TOP style's (transform.c:673), but xmlXPathNsLookup consults the node's
    /// in-scope namespaces first (xpath.c:4014-4024) — our single gathered map
    /// must carry a NESTED include's prefixes so its bodies resolve. (Direct
    /// includes' namespaces were already merged by `compile_inner`; re-merging
    /// them here is idempotent — first-wins with identical values.)
    pub(super) fn flatten_include_imports(&mut self) {
        if self.includes.is_empty() {
            return;
        }
        // Take the includes out so `self.imports`/`self.namespaces` can be
        // borrowed mutably while walking the tree (disjoint fields).
        let mut includes = std::mem::take(&mut self.includes);
        for inc in includes.iter_mut() {
            Self::attach_include_imports(&mut self.imports, &mut self.namespaces, inc);
        }
        self.includes = includes;
    }

    /// Attach ONE include's own imports (+ gathered namespaces) to the
    /// principal's chain, then recurse into ITS includes — depth-first
    /// pre-order, so an include's imports attach before its nested includes'.
    pub(super) fn attach_include_imports(
        imports: &mut Vec<Stylesheet>,
        namespaces: &mut BTreeMap<String, String>,
        inc: &mut Stylesheet,
    ) {
        imports.append(&mut inc.imports);
        for (prefix, href) in &inc.namespaces {
            namespaces
                .entry(prefix.clone())
                .or_insert_with(|| href.clone());
        }
        let mut nested = std::mem::take(&mut inc.includes);
        for n in nested.iter_mut() {
            Self::attach_include_imports(imports, namespaces, n);
        }
        inc.includes = nested;
    }

    /// Attach every CHAIN style's include tree the same way the
    /// principal's is ([`Self::flatten_include_imports`]). An imported style is
    /// parsed as its own style (xslt.c:6565 → xsltParseStylesheetUser →
    /// xsltParseStylesheetTop), so ITS includes run `xsltParseStylesheetInclude`
    /// against the imported style — their own `xsl:import` elements attach to the
    /// IMPORTED style's chain (prepended → highest precedence within it), NOT the
    /// principal's. Without this, folding the include and clearing the list would
    /// drop the nested import's registration entirely. Runs BEFORE the arena
    /// merge so the attached imports absorb with the style's own imports.
    pub(super) fn flatten_chain_include_imports(&mut self) {
        for imp in self.imports.iter_mut() {
            imp.flatten_include_imports();
            imp.flatten_chain_include_imports();
        }
    }

    /// The arena merge. Every parsed document carries DocId 0,
    /// so an imported stylesheet's NodeIds COLLIDE with the principal's — the
    /// runtime's NodeId-keyed instruction maps would corrupt the moment a
    /// chain-aware step puts imported nodes into them. Absorb each import's
    /// document into this (principal) arena at a fresh offset and rebase every
    /// NodeId the import stores; afterwards every CHAIN style's `doc` SHARES the
    /// merged arena (one `Arc`), so it stays self-consistent for its own
    /// rebased NodeIds (the chain attribute-set compile and any other
    /// chain-aware reader keep working unchanged) without a per-style clone.
    /// Include styles keep their ORIGINAL doc — the fold reads their artifacts
    /// through the principal's merged arena and drops them when it ends.
    /// Behaviourally neutral in this step: the principal's indices never move
    /// (absorption only appends) and lookup / compile_instructions still walk
    /// the principal registry only.
    /// Whether an included style — or any of its NESTED includes —
    /// declares a non-1.0/1.1 version. libxslt parses each included root through
    /// the PARENT style recursively (imports.c:265 → xsltParseStylesheetProcess →
    /// xsltParseStylesheetTop), so a nested include's version ALSO sets the
    /// parent's `forwards_compatible` (xslt.c:6146/6522). Used by the deferred
    /// unknown-element check in [`Self::compile_inner`].
    pub(super) fn include_forwards_compatible(inc: &Stylesheet) -> bool {
        if inc.forwards_compatible {
            return true;
        }
        inc.includes.iter().any(Self::include_forwards_compatible)
    }

    /// The node count the arena merge absorbs from one style's tree: its OWN
    /// document plus every imported and included document below it, each
    /// counted exactly once — the same traversal [`Self::absorb`] runs, so
    /// [`Self::merge_imports`] can reserve the merged arena in ONE allocation.
    /// A style whose document is shared clones the same count on the absorb
    /// road, so the total holds on both roads.
    fn absorbed_node_count(style: &Stylesheet) -> usize {
        let mut n = style.doc.nodes.len();
        for imp in &style.imports {
            n += Stylesheet::absorbed_node_count(imp);
        }
        for inc in &style.includes {
            n += Stylesheet::absorbed_node_count(inc);
        }
        n
    }

    /// Give every style the full path of the element that loaded it, instead of the one within the loading file.
    pub(super) fn place_loaded_files(&mut self) {
        for file in self.imports.iter_mut().chain(&mut self.includes) {
            file.loaded_at.splice(..0, self.loaded_at.iter().copied());
            file.place_loaded_files();
        }
    }

    /// Put the documents of all imports and includes into the principal's tree.
    pub(super) fn merge_imports(&mut self) -> Places {
        let mut places = Places::new(self);
        if self.imports.is_empty() && self.includes.is_empty() {
            return places;
        }
        // Pass 1 — absorb: offsets accumulate in the principal's node count as
        // each document is appended, recursively through nested imports (each
        // document is absorbed exactly once, at its own offset). The
        // included documents are absorbed too (their NodeIds are rebased so the
        // artifact move in [`Self::merge_includes_into_principal`] can read them
        // against the principal arena). The principal's doc is still UNIQUELY
        // owned here — no chain style holds a share yet — so absorption extends
        // it in place (`make_mut` would fall back to a clone, which nothing
        // shares at this point).
        let merged = Arc::make_mut(&mut self.doc);
        // Reserve the WHOLE merged arena in ONE allocation before the absorb
        // loop. The pushes below would otherwise re-copy the growing arena on
        // every Vec doubling — about 2x the final size in memcpy per closure:
        // the DocBook closure absorbs ~75k nodes into a principal arena that
        // was reserved (chars/16 at parse time) for a few thousand, so the
        // doublings cost more than the move itself. An under-count is safe —
        // the pushes fall back to doubling — but the count mirrors absorb's
        // traversal, so it lands on the dot.
        let absorbed: usize = self
            .imports
            .iter()
            .map(Stylesheet::absorbed_node_count)
            .sum::<usize>()
            + self
                .includes
                .iter()
                .map(Stylesheet::absorbed_node_count)
                .sum::<usize>();
        merged.nodes.reserve_exact(absorbed);
        for imp in self.imports.iter_mut() {
            Stylesheet::absorb(merged, imp, &mut places);
        }
        for inc in self.includes.iter_mut() {
            Stylesheet::absorb(merged, inc, &mut places);
        }
        // Pass 2 — refresh: the CHAIN styles' `doc` becomes a SHARE of the
        // FINAL merged arena (one `Arc` for the whole chain), only after all
        // absorption so no style holds a stale (shorter) arena. A per-style
        // CLONE of the whole arena cost 18-36 ms on the DocBook sheets and the
        // nodes are identical for every chain style; each style's own URL is in
        // [`Stylesheet::doc_url`]. INCLUDE styles are
        // deliberately NOT refreshed: their nodes are already in the principal's
        // arena at rebased ids, `inc.doc.url` is already the include's own href,
        // the fold resolves every artifact through the principal's merged doc
        // (`doc` parameter of [`Self::splice_include_top_level`]), and the fold
        // ends by dropping all includes — so a share per include would be built
        // and freed without ever being read.
        Stylesheet::refresh_docs(&mut self.imports, &self.doc);
        places
    }

    /// Merge the import chain's `func:function` definitions into the
    /// principal's table — `exsltFuncInit` (functions.c:141-172) scans the TOP
    /// style's definitions first (`xmlHashScanFull(ch.hash, exsltFuncRegisterFunc,
    /// ctxt)`, :161), then every import in `xsltNextImport` order (:164-169), and
    /// only a (`uri`, `name`) NOT already present is added (:107). This runs in
    /// [`Self::compile_at`] AFTER [`Self::merge_imports`], so the cloned imported
    /// defs carry their REBASED (merged-arena) NodeIds — the arena merge appends
    /// and rebases, and the clone must happen after it (cloning before it captures
    /// the pre-rebase ids, which resolve to the wrong principal nodes and the call
    /// finds no `func:result`, answering an empty string).
    ///
    /// This runs in [`Self::compile_at`] AFTER BOTH include folds
    /// ([`Self::merge_includes_into_principal`] for the principal and
    /// [`Self::fold_chain_includes`] for the chain styles), because the principal's
    /// hash at that point already holds every INCLUDED definition — an include is
    /// parsed INTO the parent style at compile time (imports.c:265) — and the C
    /// skips an imported definition whose key is taken (:107-108). So an INCLUDE
    /// beats an IMPORT (probe own/imp-inc). Folding the chain styles'
    /// includes first also makes THEIR included definitions chain-reachable, as
    /// `xsltNextImport` (imports.c:297-310) walks them.
    ///
    /// A principal/included collision is NOT handled here — it is fatal at
    /// compile time in [`Self::merge_includes_into_principal`] (xslt.c:6715).
    pub(super) fn merge_chain_func_defs(&mut self) {
        let inherited: Vec<FuncDef> = self
            .import_chain()
            .into_iter()
            .skip(1)
            .flat_map(|st| st.func_defs.clone())
            .collect();
        for d in inherited {
            if !self
                .func_defs
                .iter()
                .any(|x| x.uri == d.uri && x.name == d.name)
            {
                self.func_defs.push(d);
            }
        }
    }
}

impl Stylesheet {
    /// Fold every included stylesheet's compiled artifacts into `self`.
    /// libxslt parses the included root INTO the including style
    /// (`xsltParseStylesheetProcess(style, include->doc)`, imports.c:265), so its
    /// templates/variables/keys end up in that style's registry/globals/keys —
    /// there is no precedence separation (unlike import). Called for the principal
    /// here, and for each chain style by [`Self::fold_chain_includes`] (an imported style's
    /// includes fold into the imported style). Runs AFTER
    /// [`Self::merge_imports`] absorbed the includes' documents, so each include's
    /// stored NodeIds are already rebased into the principal arena.
    ///
    /// Templates are RE-REGISTERED against the merged arena: the rebased `elem`
    /// reads its own attributes and pattern from the merged tree (the include's
    /// namespace declarations are reachable from the rebased ancestor chain),
    /// and the duplicate-name / pattern checks run exactly as for a principal
    /// template. An included LITERAL-RESULT root is the exception —
    /// its `elem` is a DOCUMENT node, so it is registered through
    /// [`TemplateRegistry::add_folded_literal_template`] instead (libxslt builds
    /// that template directly, xslt.c:6530-6544). The WHOLE registry is
    /// rebuilt in the MERGED document order ([`Self::merged_template_order`]) —
    /// libxslt parses an included root THROUGH the parent style at the
    /// `xsl:include` element's position, so an included template is registered
    /// THERE, not after all of the principal's own; an equal-priority tie is
    /// decided by that order (pattern.c:2173/2194 — the LAST registration wins).
    /// Globals are spliced at the include's position too ([`Self::splice_include_globals`]); keys
    /// are appended in the include's
    /// document order. The `top_level` entries are spliced at the include's
    /// position so the pipeline's `check_supported` and the attribute-set/output
    /// readers see them.
    ///
    /// `diags` collects the compile-time diagnostics this fold
    /// raises — the ONE place a CROSS-FILE `xsl:decimal-format` duplicate is
    /// visible (see the recompute below). Same stderr stream as the per-file
    /// `compile_inner` lines, sorted by [`CompileDiag::path`] at the end.
    pub(super) fn merge_includes_into_principal(
        &mut self,
        places: &Places,
        diags: &mut Vec<CompileDiag>,
    ) {
        // The registration order first — an immutable walk over
        // `self.top_level` + `self.includes`, before either list is rewritten.
        let tmpl_order = self.merged_template_order();
        let mut files = Vec::new();
        self.push_included_files(&mut files);
        self.included_files = files;
        // Collect first (clone) so the registry re-registration below does not
        // borrow `self.includes` while `self.registry`/`self.doc` are borrowed.
        let mut acc = IncludeFold::default();
        // The collection recurses into NESTED includes (depth-first,
        // declaration order) — libxslt parses each included root through the
        // PARENT style, so a nested include's templates/variables/keys also end
        // up in the PRINCIPAL's registry/globals/keys.
        Self::collect_include_folds(
            &self.includes,
            &self.exclude_ns,
            &self.extension_prefixes,
            &mut acc,
        );
        // Splice the included GLOBALS at each `xsl:include` element's
        // DOCUMENT-ORDER position instead of appending them at the end. libxslt
        // parses the included root THROUGH the parent style
        // (imports.c:265 → xsltParseStylesheetTop), so its `xsl:param` /
        // `xsl:variable` register in the parent's `style->variables` THERE;
        // `xsltRegisterGlobalVariable` PREPENDS (variables.c:1419-1420), so that
        // list is REVERSE document order and `xsltEvalGlobalVariables`
        // (variables.c:1299-1336) fills `ctxt->globalVars` from the head — the
        // LAST declaration of a (`name`, `ns_uri`) IN DOCUMENT ORDER wins
        // (xalan/variableerr10/11 within one document; probe s1/s6/s8/s10 across
        // an include). Appending put every included declaration LAST, which
        // handed the include the win even when the principal declares the name
        // AFTER the include. The spine is `self.top_level`, walked
        // BEFORE the splice below rewrites it.
        self.globals = self.splice_include_globals();
        self.keys.extend(acc.keys);
        // The principal's OWN table, before the fold grows it — the spine walk
        // below seeds its running exclusion stack with it (the C's stack starts
        // at the principal root's hrefs, xslt.c:6487, and each include pushes
        // its root's onto the SAME stack, never popped — imports.c:259-263).
        let own_excl = self.exclude_ns.clone();
        self.exclude_ns.extend(acc.exclude_ns);
        // The extension-prefix union is NOT taken from `acc` here.
        // It is built beside the spine splice below (`registered`), in the SAME
        // registration order `collect_one_include` uses — the splice is the walk
        // that knows WHERE each include sits, and the boundary counts it records
        // only index into that list. `acc.ext_prefixes` stays as the dedup state
        // inside `collect_one_include`.
        self.func_defs.extend(acc.func_defs);
        // Splice each include's top-level artifacts at the Include
        // entry's DOCUMENT-ORDER position. libxslt parses the included root
        // through the parent style (xslt.c:6219 → xsltParseStylesheetTop), so
        // the include's own `xsl:output` / `xsl:strip-space` / `xsl:attribute-set`
        // entries land in the parent's top level AT that point — not appended at
        // the end. A nested `xsl:include` entry is replaced by the nested
        // include's own entries (recursively). Recompute the stylesheet-owned
        // values (version / output / space_rules) from the merged list afterwards
        // so an included `xsl:output` reaches the result declaration and the
        // strip-space rules reach the input (the TODO at imports.c:259-263: these
        // values accumulate per included module). The re-validated `output`
        // re-runs the fatal checks on the include's entries — they already passed
        // in the child's `compile_inner`, so no new error can appear.
        let mut spliced: Vec<(TopLevelKind, NodeId)> = Vec::new();
        // The INCLUDED sets' owner URLs, collected beside the
        // splice (see [`Self::splice_include_top_level`]).
        let mut attr_owners: Vec<(NodeId, String)> = Vec::new();
        // The token list in REGISTRATION order, seeded with this
        // style's OWN root tokens. An included root's tokens are appended as its
        // `xsl:include` element is reached (imports.c:265 → xslt.c:6488), so the
        // list grows exactly as libxslt's `style->nsDefs` does.
        let mut registered: Vec<String> = self.extension_prefixes.clone();
        // The tokens visible while each spine body is parsed, keyed
        // by the spine node (see [`Stylesheet::ext_upto`]).
        let mut ext_upto: BTreeMap<NodeId, u32> = BTreeMap::new();
        // The exclusion stack in PARSE order, seeded with the principal's OWN
        // table (`own_excl`). Each include pushes its root's hrefs onto it as
        // its spine position is reached — the C's exclPrefixTab (xslt.c:6487,
        // never popped, imports.c:259-263) — and every entry records the stack
        // LENGTH at its position (see [`Stylesheet::excl_upto`]). The dedup rule
        // (href not already present, exclPrefixPush xslt.c:164-168) and the
        // include order are the same [`Stylesheet::collect_one_include`] folded
        // into `acc.exclude_ns`, so the final stack equals the extended
        // [`Stylesheet::exclude_ns`] and every boundary is a prefix of it.
        let mut excl_sofar: Vec<String> = own_excl;
        let mut excl_upto: BTreeMap<NodeId, usize> = BTreeMap::new();
        {
            let mut nested = self.includes.iter();
            for &(k, n) in &self.top_level {
                if k == TopLevelKind::Include {
                    if let Some(child) = nested.next() {
                        Self::splice_include_top_level(
                            child,
                            &mut spliced,
                            &mut attr_owners,
                            &mut registered,
                            &mut ext_upto,
                            &mut excl_sofar,
                            &mut excl_upto,
                        );
                    }
                }
                spliced.push((k, n));
                ext_upto.insert(n, registered.len() as u32);
                excl_upto.insert(n, excl_sofar.len());
            }
        }
        self.newer_from = self.first_newer_version();
        self.top_level = spliced;
        self.extension_prefixes = registered;
        self.ext_upto = ext_upto;
        self.excl_upto = excl_upto;
        self.attr_set_owners = attr_owners;
        // The functions of an included file stand where the include does (imports.c:265).
        let place: HashMap<NodeId, usize> = (self.top_level.iter().enumerate())
            .map(|(at, &(_, node))| (node, at))
            .collect();
        self.func_defs
            .sort_by_key(|def| place.get(&def.node).copied());
        // REBUILD the registry in the merged document order — the
        // principal's own templates AND the included ones interleaved at each
        // `xsl:include` element's position. Re-registering EVERY template (not
        // just the included ones) is what makes the order right: libxslt parses
        // the included root through the parent style AT that point
        // (imports.c:265 → xslt.c:6219), so a principal template written AFTER
        // the `xsl:include` is registered LAST and wins an equal-priority tie.
        // `Template.position` (pattern.c:2044 — the registration index) and the
        // tie-insertion order of every bucket list follow from it.
        let mut registry = TemplateRegistry::default();
        for (elem, url, literal) in tmpl_order {
            if literal {
                // An included LITERAL-RESULT root is not an
                // `xsl:template` element — libxslt builds its implicit
                // `match="/"` template directly (xslt.c:6530-6544). Going
                // through `add_template` would re-read `@match`/`@name` off the
                // document node and fail.
                let added = registry.add_folded_literal_template(&self.doc, elem, url);
                self.rejected |= added.is_err();
            } else {
                // The messages come from here, not from the pass over the file of its own: only here it is known which
                // names stand twice.
                let before = diags.len();
                let file = url.clone().or_else(|| self.doc_url.clone());
                let added = registry.add_template(&self.doc, elem, url, file.as_deref(), diags);
                self.rejected |= added.is_err();
                stamp_nested(diags, before, places.loaded_at(elem));
            }
        }
        self.registry = registry;
        self.version = stylesheet_version(&self.doc, &self.top_level);
        // A THROWAWAY sink — every xsl:output arm was already
        // recorded by its OWN document's `compile_inner` (with that file's URL,
        // like `xsltPrintErrorContext`); the merged arena has lost the include
        // nodes' URLs, so re-recording here would print each nested line twice
        // (the same rule as the template re-register above).
        self.output =
            parse_output_settings(&self.doc, &self.top_level, &mut Vec::new()).unwrap_or_default();
        // NO sink — every declaration's unbound-prefix warning
        // was already recorded by its OWN document's `compile_inner` pass (the
        // principal's at its position, an included one's stamped at the include),
        // so re-recording here would print each line twice — the same guard as
        // the `xsl:decimal-format` recompute below.
        // The Option<Error> is dropped on purpose — a
        // declaration with a child already failed its OWN document's
        // `compile_inner`, so it never reaches the fold (the same reasoning as
        // the throwaway sinks above).
        self.space_rules = parse_space_rules(&self.doc, &self.top_level, None).0;
        // An included root's `xsl:decimal-format` declarations register
        // into the PARENT style at the include element's DOCUMENT-ORDER position
        // (imports.c:252-265 → xsltParseStylesheetTop), so recompute them from
        // the spliced list — the same recompute version/output/space_rules above
        // do. The principal's own declarations are re-parsed from scratch (the
        // list starts at the bare DEFAULT), so the order and the duplicate check
        // come out exactly as libxslt's interleaved parse.
        // This recompute re-parses every
        // declaration, but each one was already recorded when its OWN document's
        // `compile_inner` ran (an include child's lines carry the child's URL,
        // exactly like libxslt's xsltPrintErrorContext, xsltutils.c:695-696) — so
        // re-recording a same-file / import line here would print it twice
        // (handing over `places` suppresses those). What NO per-file pass can
        // see is a CROSS-FILE duplicate (principal vs include): libxslt has ONE
        // `style->decimalFormat` list (the included root parses INTO the parent
        // style, imports.c:265), so its duplicate check at xslt.c:1445-1452 sees
        // every declaration, while ours parses per-file and merges here. This is
        // the ONE place that sees the collision, so it records THAT line — with
        // the offending node's own URL and the loading include's position. An
        // error was counted by the file's own pass.
        let (doc, top_level) = (&self.doc, &self.top_level);
        self.decimal_formats =
            parse_decimal_formats(doc, top_level, &self.imports, diags, Some(places)).0;
        self.includes.clear();
    }

    /// Fold the included files into the style that includes them, for this style and all its imports, and look for
    /// names that are taken. Answers whether anything is wrong with one of these styles.
    pub(super) fn finish_declarations(
        &mut self,
        places: &Places,
        imported: bool,
        diags: &mut Vec<CompileDiag>,
    ) -> bool {
        let before = diags.len();
        if !self.includes.is_empty() {
            self.merge_includes_into_principal(places, diags);
        }
        self.check_names(places, diags);
        // The messages of an import count for its own style (imports.c:171).
        for diag in &mut diags[before..] {
            diag.imported = imported;
        }
        let mut rejected = self.rejected;
        for import in &mut self.imports {
            rejected |= import.finish_declarations(places, true, diags);
        }
        rejected
    }

    /// Look for global variables (variables.c:1405-1416) and functions (functions.c:570-576) of the same name. libxslt
    /// does so after it compiled the element's content.
    fn check_names(&mut self, places: &Places, diags: &mut Vec<CompileDiag>) {
        let before = diags.len();
        let mut report = |node, message| {
            let diag = places.diag(&self.doc, node, message, DiagSeverity::Error);
            diags.push(after_content(diag));
        };
        check_global_var_redefinitions(&self.globals, &mut report);
        let mut known = HashSet::new();
        for def in &self.func_defs {
            if !known.insert((&def.uri, &def.name)) {
                report(def.node, duplicate_function(&def.uri, &def.name));
            }
        }
        self.rejected |= diags.len() > before;
    }

    /// Append one include's top-level entries in document order,
    /// replacing each nested `xsl:include` entry with the nested include's own
    /// entries (recursively) — mirroring libxslt parsing the included root
    /// through the parent style.
    ///
    /// A literal-result include contributes ONE
    /// [`TopLevelKind::LiteralResultTemplate`] entry for its document node. Its
    /// own `top_level` is EMPTY (xslt.c:6519-6544 builds the implicit
    /// `match="/"` template directly — `template->elem = (xmlNodePtr) doc`), so
    /// walking `inc.top_level` here added nothing and the engine-start walk's
    /// spine-miss fallback put that body AFTER the principal's whole top level,
    /// while libxslt parses it at the `xsl:include` element's position
    /// (imports.c:265 → `xsltParseStylesheetProcess`). The template itself is
    /// registered by [`Self::push_include_templates`] /
    /// [`TemplateRegistry::add_folded_literal_template`], already at THIS
    /// position — the spine entry only gives the walk the place.
    ///
    /// Every `xsl:attribute-set` entry pushed here comes from
    /// `inc`'s document, so its URL goes into `owners` — a set has no artifact
    /// carrying an `owner_url`, and its NESTED body's engine-start payloads must
    /// name THAT file (`xsltPrintErrorContext` reads `node->doc->URL`,
    /// xsltutils.c:695-696). The recursion stamps each NESTED include with ITS
    /// own url (`child.doc.url`), so a doubly-included set names the innermost
    /// file. A set whose include carries no URL is left unstamped (unreachable
    /// via `xsltproc` — every include is loaded with its own href as the base).
    ///
    #[allow(clippy::too_many_arguments)]
    pub(super) fn splice_include_top_level(
        inc: &Stylesheet,
        out: &mut Vec<(TopLevelKind, NodeId)>,
        owners: &mut Vec<(NodeId, String)>,
        registered: &mut Vec<String>,
        upto: &mut BTreeMap<NodeId, u32>,
        excl_sofar: &mut Vec<String>,
        excl_upto: &mut BTreeMap<NodeId, usize>,
    ) {
        // The included root's exclusion hrefs push onto the running exclusion
        // stack BEFORE its body is walked — xsltParseStylesheetProcess calls
        // xsltParseStylesheetExcludePrefix (xslt.c:6487) and only then parses
        // the top (:6499), and the stack is never popped between includes
        // (imports.c:259-263). Dedup by href is the same rule the fold applies
        // (exclPrefixPush, xslt.c:164-168), so the final stack equals the
        // extended [`Stylesheet::exclude_ns`].
        Self::push_unique_tokens(excl_sofar, &inc.exclude_ns);
        // The included root's OWN tokens register on the PARENT
        // BEFORE its body is walked — xsltParseStylesheetProcess calls
        // xsltParseStylesheetExtPrefix (xslt.c:6488) and only then
        // xsltParseStylesheetTop (:6499). So they are visible to every entry of
        // THIS root, and to the parent's entries that follow the `xsl:include`.
        Self::push_unique_tokens(registered, &inc.extension_prefixes);
        // A literal-result root has no top level and never
        // includes, so its single implicit template (elem = the document node) is the whole
        // contribution — one entry, at THIS position.
        if inc.kind == RootKind::LiteralResult {
            for t in &inc.registry.templates {
                out.push((TopLevelKind::LiteralResultTemplate, t.elem));
                upto.insert(t.elem, registered.len() as u32);
                excl_upto.insert(t.elem, excl_sofar.len());
            }
            return;
        }
        let url = inc.doc.url.clone();
        let mut nested = inc.includes.iter();
        for &(k, n) in &inc.top_level {
            if k == TopLevelKind::Include {
                if let Some(child) = nested.next() {
                    // A NESTED include's tokens register as ITS position is
                    // reached, so they are NOT visible to this root's earlier
                    // entries — the recursion appends them here.
                    Self::splice_include_top_level(
                        child, out, owners, registered, upto, excl_sofar, excl_upto,
                    );
                }
            } else {
                if k == TopLevelKind::AttributeSet {
                    if let Some(u) = url.as_deref() {
                        owners.push((n, u.to_string()));
                    }
                }
                out.push((k, n));
                upto.insert(n, registered.len() as u32);
                excl_upto.insert(n, excl_sofar.len());
            }
        }
    }

    /// Append `tokens` to `list`, skipping ones already present — the same
    /// dedup [`Self::collect_one_include`] applies to `acc.ext_prefixes` and
    /// `acc.exclude_ns`, so the lists stay equal and the boundary counts
    /// recorded beside the spine index into the same registration order. Used
    /// for both the extension-prefix list and the exclusion-href stack
    /// (exclPrefixPush, xslt.c:164-168).
    pub(super) fn push_unique_tokens(list: &mut Vec<String>, tokens: &[String]) {
        for pfx in tokens {
            if !list.contains(pfx) {
                list.push(pfx.clone());
            }
        }
    }

    /// The merged GLOBAL list — the principal's own declarations in
    /// document order with every `xsl:include`d file's declarations spliced in
    /// AT its `xsl:include` element's position (recursively through nested
    /// includes). The caller must run this BEFORE the `top_level` splice
    /// removes the `Include` entries.
    pub(super) fn splice_include_globals(&self) -> Vec<GlobalVar> {
        let mut out: Vec<GlobalVar> = Vec::new();
        // The principal's own declarations carry no `owner_url` (the
        // declaring chain style's own document), so `None` stamps nothing.
        Self::push_spine_globals(self, None, &mut out);
        out
    }

    /// One stylesheet's GLOBAL declarations in libxslt's REGISTRATION
    /// order — `inc.top_level` is the spine (document order) and `inc.globals`
    /// is its 1:1 projection (`compile_globals` pushes exactly one entry per
    /// Variable/Param), so the two pair positionally exactly like an `Include`
    /// entry pairs with `self.includes`. A nested `xsl:include`'s declarations
    /// are spliced in at ITS position, recursively.
    ///
    /// `url` stamps every declaration that comes from `inc` itself
    /// (an included file's declaration lives in that file's
    /// document, so its one-argument `document()` resolves against it); a
    /// nested include stamps its OWN url. `None` = the declaring style's own
    /// document.
    pub(super) fn push_spine_globals(
        inc: &Stylesheet,
        url: Option<&str>,
        out: &mut Vec<GlobalVar>,
    ) {
        let mut own = inc.globals.iter().peekable();
        let mut nested = inc.includes.iter();
        for &(k, node) in &inc.top_level {
            match k {
                TopLevelKind::Variable | TopLevelKind::Param => {
                    // One without a proper name is not in the list.
                    if let Some(g) = own.next_if(|global| global.node == node) {
                        out.push(stamped_owner(g, url));
                    }
                }
                TopLevelKind::Include => {
                    if let Some(child) = nested.next() {
                        Self::push_spine_globals(child, child.doc.url.as_deref(), out);
                    }
                }
                _ => {}
            }
        }
        // Defensive: a declaration the spine did not pair (it cannot happen —
        // `compile_globals` projects one per Variable/Param entry, and a
        // literal-result root has neither) keeps its relative order.
        for g in own {
            out.push(stamped_owner(g, url));
        }
    }

    /// The template REGISTRATION order of the merged stylesheet —
    /// every `xsl:template` the principal ends up with, in the order libxslt
    /// registers them: document order, with an included document's templates
    /// spliced in at its `xsl:include` element's position (and a nested include's
    /// at ITS position inside the included document). Each entry is
    /// (elem, owner_url, literal): `None` for the principal's own templates, the
    /// included file's URL for theirs (`xsltParseStylesheetInclude`
    /// parses the included root with `style->doc = include->doc` installed,
    /// imports.c:252-269). `literal` marks the implicit template of an included
    /// LITERAL-RESULT root: its `elem` is that document's NODE, not
    /// an `xsl:template` element, so the rebuild registers it through
    /// [`TemplateRegistry::add_folded_literal_template`] instead.
    pub(super) fn merged_template_order(&self) -> Vec<(NodeId, Option<String>, bool)> {
        let mut out: Vec<(NodeId, Option<String>, bool)> = Vec::new();
        // The `Include` top-level entries and `self.includes` are BOTH in
        // document order, so they pair up positionally (the same pairing the
        // top-level splice above uses).
        let mut nested = self.includes.iter();
        for &(k, n) in &self.top_level {
            match k {
                TopLevelKind::Template => out.push((n, None, false)),
                TopLevelKind::Include => {
                    if let Some(child) = nested.next() {
                        Self::push_include_templates(child, &mut out);
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Note the files this style includes, each followed by the ones it includes itself.
    fn push_included_files(&self, out: &mut Vec<IncludedFile>) {
        // Pairs up like the templates above.
        let elements = self.top_level.iter();
        let elements = elements.filter(|(kind, _)| *kind == TopLevelKind::Include);
        for (&(_, include), file) in elements.zip(&self.includes) {
            out.push(IncludedFile {
                include,
                root: file.root,
                url: file.doc.url.clone(),
            });
            file.push_included_files(out);
        }
    }

    /// One include's templates in document order, recursing into its
    /// nested includes at each `xsl:include` entry's position. A literal-result
    /// include has no top level — its single implicit template (elem = the
    /// document node, xslt.c:6530-6544) folds whole, stamped with its URL and
    /// the `literal` flag.
    pub(super) fn push_include_templates(
        inc: &Stylesheet,
        out: &mut Vec<(NodeId, Option<String>, bool)>,
    ) {
        let url = inc.doc.url.clone();
        if inc.kind == RootKind::LiteralResult {
            for t in &inc.registry.templates {
                out.push((t.elem, url.clone(), true));
            }
            return;
        }
        let mut nested = inc.includes.iter();
        for &(k, n) in &inc.top_level {
            match k {
                TopLevelKind::Template => out.push((n, url.clone(), false)),
                TopLevelKind::Include => {
                    if let Some(child) = nested.next() {
                        Self::push_include_templates(child, out);
                    }
                }
                _ => {}
            }
        }
    }

    /// Collect the fold artifacts of one or more included stylesheets.
    /// Root-owned stylesheet values fold with dedup against the principal's
    /// current tables AND the accumulator: libxslt parses each included root
    /// through the PARENT style (imports.c:252-265 → xslt.c:6479-6493),
    /// pushing exclude-result-prefixes into the parent's exclPrefixTab
    /// (deduped, xslt.c:164-168) and registering extension-element-prefixes
    /// (xslt.c:6488). Nested includes fold the same way (their roots go
    /// through the parent style too).
    ///
    /// TEMPLATES are not collected here — the registration order is
    /// the merged DOCUMENT order (libxslt registers each top-level
    /// `xsl:template` while parsing the top level, xslt.c:6242, with an
    /// included document's templates spliced in at its `xsl:include` position),
    /// computed by [`Self::merged_template_order`]. GLOBALS are not
    /// collected here either — they are spliced at the same position by
    /// [`Self::splice_include_globals`]. Keys and the root-owned prefix tables
    /// fold here.
    pub(super) fn collect_include_folds(
        includes: &[Stylesheet],
        excl: &[String],
        ext: &[String],
        acc: &mut IncludeFold,
    ) {
        for inc in includes {
            Self::collect_one_include(inc, excl, ext, acc);
        }
    }

    pub(super) fn collect_one_include(
        inc: &Stylesheet,
        excl: &[String],
        ext: &[String],
        acc: &mut IncludeFold,
    ) {
        // Every artifact of this include lives in the INCLUDED
        // document, so stamp it with that file's URL — a one-argument
        // `document()` inside any of them resolves against it
        // (functions.c:327-328 — `tctxt->inst->doc`; imports.c:252-269 installs
        // `style->doc = include->doc` while parsing the included top level).
        // `inc.doc.url` is the include's own href — load_include parses with
        // `parse_at(.., Some(&uri), ..)`, and an include style keeps its
        // ORIGINAL doc (only chain styles get the merged-arena clone).
        let url = inc.doc.url.clone();
        // The GLOBALS are NOT collected here — they are spliced at the
        // Include element's document-order position in
        // [`Self::splice_include_globals`] (the same URL stamping happens there).
        for k in inc.keys.iter().cloned() {
            let mut k = k;
            k.owner_url = url.clone();
            acc.keys.push(k);
        }
        // The top_level entries are NOT accumulated here — they are
        // spliced at the Include position in `merge_includes_into_principal`
        // (document order), not appended at the end.
        for href in &inc.exclude_ns {
            if !excl.contains(href) && !acc.exclude_ns.contains(href) {
                acc.exclude_ns.push(href.clone());
            }
        }
        // 4a-2e: an included root's `func:function` definitions
        // register in the SAME stylesheet-level hash (imports.c:265 parses the
        // included root through the parent style), so they are accumulated here.
        // NO dedup — two includes (or a nested one) may declare the
        // same key, and libxslt FAILS the load on the second registration
        // (functions.c:570-576 → xslt.c:6715). The fold in
        // [`Self::merge_includes_into_principal`] reports it.
        // Stamp the definitions with the INCLUDED file's URL,
        // exactly like the keys above — a `func:function` body's engine-start
        // payload names `node->doc->URL` (xsltutils.c:695-696).
        for mut d in inc.func_defs.iter().cloned() {
            d.owner_url = url.clone();
            acc.func_defs.push(d);
        }
        for pfx in &inc.extension_prefixes {
            if !ext.contains(pfx) && !acc.ext_prefixes.contains(pfx) {
                acc.ext_prefixes.push(pfx.clone());
            }
        }
        if inc.kind == RootKind::LiteralResult {
            // No top level, no nested includes — nothing else to collect (its
            // implicit template folds via `push_include_templates`).
            return;
        }
        // The top-level `Include` entries and `inc.includes` are BOTH in
        // document order (compile_inner loads includes while scanning the top
        // level), so they pair up positionally.
        let mut nested = inc.includes.iter();
        for &(k, _) in &inc.top_level {
            if k == TopLevelKind::Include {
                if let Some(child) = nested.next() {
                    Self::collect_one_include(child, excl, ext, acc);
                }
            }
        }
    }
}

/// libxslt's `XSLT_MAX_NESTING` (imports.c:56) — the import/include chain
/// depth cap; the depth counts every stylesheet in the parent chain, and
/// visiting the 40th is the error (imports.c:70-73/86-89).
pub(super) const XSLT_MAX_NESTING: usize = 40;

/// ONE level of libxslt's cycle-check state: the `xsltStylesheetPtr` that is
/// parsing a document, as `xsltCheckCycle` (imports.c:58-103) sees it. The
/// chain runs from the style parsing THIS document upwards through
/// `style->parent` (the import chain).
///
/// A level carries TWO lists, and the C picks the WORD by
/// which one matched (:76 "imported" for `ancestor->doc->URL`, :92 "included"
/// for `docptr->doc->URL`):
///
/// * `doc` is `style->doc->URL` — the document CURRENTLY parsed into this style. For an INCLUDE
///   that is the INCLUDED document, not the includer's own: imports.c:252-253 swaps `style->doc =
///   include->doc` for the whole nested parse and restores it at :269, so the includer's own URL is
///   invisible to the check while its include is being read. That is why a mutual include is caught
///   one level DEEPER than a chain of the includer's own URL would suggest — probed (t1 → t1a → t1b
///   → t1a): the judge answers `file …/t1b.xsl line 3 element include` + `recursion detected on
///   included URL …/t1a.xsl`.
/// * `includes` is `style->includes` — the documents this style has included, MOST RECENT FIRST
///   (imports.c:255-256 pushes, :268 pops), walked at :84-97. Ancestors keep theirs: an ancestor
///   suspended inside its own include has that document on its stack (probed: t5 → t5a → t5b, where
///   t5's `doc` is t5a — the document it is parsing — and t5b's include of t5a answers `imported
///   URL t5a` off that ancestor entry).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CycleLevel {
    /// `style->doc->URL`; NULL when the document has no URL (`xmlStrEqual` is
    /// false for a NULL first argument, imports.c:75).
    pub(super) doc: Option<String>,
    /// `style->includes`, most recent first.
    pub(super) includes: Vec<Option<String>>,
}

impl CycleLevel {
    /// A style whose document is `doc` and which has included nothing yet —
    /// the shape of a freshly created style (imports.c:171 →
    /// xsltParseStylesheetImportedDoc, xslt.c:6565) and of the principal.
    pub(super) fn own(doc: Option<String>) -> Self {
        Self {
            doc,
            includes: Vec::new(),
        }
    }
}

/// The import/include cycle check (`xsltCheckCycle`, imports.c:58-103). The
/// depth counts EVERY entry the C walks — each ancestor's document AND each of
/// its included documents (:70 and :86 share one `depth`) — and a URI equal to
/// one of them is recursion, worded by the list it came from. A NULL URL never
/// matches (`xmlStrEqual(NULL, URI)` is false, :75).
///
/// ALL THREE arms record their pair, at the element whose import/include raised them:
/// `xsltTransformError(NULL, style, cur, …)` prints `xsltPrintErrorContext`'s line through `cur`
/// and then the message (xsltutils.c:780-782). Probed + `p1b.xsl` (a mutual import): the judge
/// answers `compilation error: file …/p1b.xsl line 3 element import` + `recursion detected on
/// imported URL …/p1.xsl` and then the LATER `xsl:key` pair — so the line belongs at the NESTED
/// element, stamped by the loading import's path ([`stamp_nested`] does that for free), and NOT
/// appended behind the principal's.
///
/// The C walks the chain ONE ancestor at a time and checks the DEPTH before the
/// URI at EVERY step (:69-79, :85-90), so the depth only reaches 40 at the LAST
/// entry: a 40-deep chain whose FIRST entry matches the URI answers `recursion
/// detected`, while the old whole-chain-length test answered `maximum nesting
/// depth exceeded` for it. The loop below reproduces the C's order exactly.
pub(super) fn check_cycle(
    doc: &Document,
    node: NodeId,
    diags: &mut Vec<CompileDiag>,
    uri: &str,
    chain: &[CycleLevel],
) -> Result<(), Error> {
    let mut depth = 0usize;
    for level in chain {
        // imports.c:70-73 — `++depth >= XSLT_MAX_NESTING` BEFORE the URI compare.
        depth += 1;
        if depth >= XSLT_MAX_NESTING {
            return Err(reject_at(
                doc,
                node,
                diags,
                format!("maximum nesting depth exceeded: {uri}"),
            ));
        }
        // imports.c:75-78 — `xmlStrEqual(ancestor->doc->URL, URI)`.
        if level.doc.as_deref() == Some(uri) {
            return Err(reject_at(
                doc,
                node,
                diags,
                format!("recursion detected on imported URL {uri}"),
            ));
        }
        // imports.c:84-97 — `ancestor->includes` walks the
        // style's own included documents, with its OWN `++depth` (:86) and its
        // OWN wording (:92-93).
        for inc in &level.includes {
            depth += 1;
            if depth >= XSLT_MAX_NESTING {
                return Err(reject_at(
                    doc,
                    node,
                    diags,
                    format!("maximum nesting depth exceeded: {uri}"),
                ));
            }
            if inc.as_deref() == Some(uri) {
                return Err(reject_at(
                    doc,
                    node,
                    diags,
                    format!("recursion detected on included URL {uri}"),
                ));
            }
        }
    }
    Ok(())
}

/// Load one `xsl:import` element — `xsltParseStylesheetImport`
/// (imports.c:116-192). Every failure is `style->errors++` → the stylesheet
/// load fails (xslt.c:6165-6166 + 6715): a missing `@href` (plain, no-namespace
/// attribute — `xmlGetNsProp(cur, "href", NULL)`, imports.c:128), a URI that
/// cannot be built against the element's base (imports.c:135-140),
/// an unreadable/unparseable imported file (imports.c:163-168 — the file is
/// parsed with `XSLT_PARSE_OPTIONS` at the resolved URI, so the imported
/// document's URL IS that URI and ITS imports resolve against it), or a
/// compile error inside the imported stylesheet (`xsltParseStylesheetImportedDoc`
/// returns NULL → imports.c:179-181). The security check (imports.c:149-161) asks the
/// program's own preferences; xsltproc never sets a read check.
pub(super) fn load_import(
    doc: &Document,
    node: NodeId,
    outer: Outer,
    diags: &mut Vec<CompileDiag>,
) -> Result<Stylesheet, Error> {
    let (chain, doc_loader) = (outer.chain, outer.hooks.loader);
    // imports.c:128-133: `xmlGetNsProp(cur, "href", NULL)` reads
    // the NO-namespace attribute only, and the missing arm is
    // `xsltTransformError(NULL, style, cur, "xsl:import : missing href attribute")`
    // → the context line + the message, then `goto error` (style->errors++).
    let href = match plain_attr(doc, node, "href") {
        Some(h) => h.to_string(),
        None => {
            return Err(reject_at(
                doc,
                node,
                diags,
                "xsl:import : missing href attribute".to_string(),
            ));
        }
    };
    // imports.c:135-136 resolves @href against `xmlNodeGetBase(style->doc, cur)` — the IMPORT
    // ELEMENT'S OWN xml:base chain (its ancestors, then the document URL), NOT merely this style's
    // document URL. `xsl:include` does the same. Probed: I1 (`xml:base='sub/' href='imp.xsl'`) the
    // oracle loads `sub/imp.xsl`; I2 (a
    // base naming nothing) the oracle FAILS and we load `imp.xsl`; I4 (root `sub/` + element
    // `deep/`) we fail; I6 (an import INSIDE an import carrying a base) we report "recursion
    // detected"; I7 — a global `document('data.xml')` in the imported sheet — prints SUB on the
    // oracle (the imported file is `sub/imp.xsl`) and TOP on ours. The document-URL fallback of
    // `node_base` IS chain[0] — every style's doc is parsed with the resolved URI as its URL
    // (parser.rs:3899) and compiled with the same string as `base_uri` — so the no-xml:base shapes
    // are unchanged. The cycle check below keeps `chain`: `xsltCheckCycle` compares against
    // `ancestor->doc->URL` (imports.c:75/91), not against the resolved base. xmlBuildURI returns
    // NULL when the REFERENCE fails xmlParseURIReference (uri-2.11.9.c:1925-1931 — the `goto done`
    // is BEFORE the scheme shortcut at :1932-1938 AND BEFORE the `xmlSaveUri(ref)` retry a BASE
    // failure takes at :1947-1951), and imports.c:137-140 then raises `xsl:import : invalid URI
    // reference` and the load FAILS. The base validation inside build_uri covers only the BASE.
    // Probed: import-drive-back `href='C:\...\imp.xsl'` — the oracle raises this error, we used to
    // build the URI and LOAD the file. imports.c:137-141: the pair, then `goto error`.
    let base = doc.node_base(node);
    let Some(uri) = crate::parse::parser::build_uri(&href, base.as_deref()) else {
        return Err(reject_at(
            doc,
            node,
            diags,
            format!("xsl:import : invalid URI reference {href}"),
        ));
    };
    // imports.c:143-144 calls `xsltCheckCycle(style, cur, URI)`
    // and `goto error` on -1; the check itself records (see [`check_cycle`]).
    check_cycle(doc, node, diags, &uri, chain)?;
    // imports.c:145 loads through `xsltLoadStyleDocument` →
    // `xmlLoadExternalEntity`, so a resource found under a `--path` entry carries
    // the CANDIDATE as its document URL (SAX2.c:1007-1009) and its own imports
    // resolve against THAT. Without `--path` the two names are equal.
    //
    // imports.c:163-169 has ONE arm for BOTH failures: a file that is not there and a file that is
    // there but does not PARSE both leave `xsltDocDefaultLoader` NULL, so both record `xsl:import :
    // unable to load <URI>`. libxml2's own `parser error :` block in front of it is the loader's,
    // not this arm's.
    //
    // The loader rows are recorded BEFORE the pair on the READ
    // failure arm (the load itself failed: `xmlLoadExternalEntity` answered NULL
    // and [`xsltprocExternalEntityLoader`] printed its warning — xsltproc.c:189-197).
    // The PARSE failure arm leaves NO loader rows (the file WAS loaded; the parse
    // failed — libxml2's parser-error block is the debt
    // above). NEITHER arm's Err carries text of its own any more: the pair is in
    // the sink, and the CLI must not print it again. The C's CLI prints NOTHING at the end of a
    // failed
    // compile (xsltproc.c:850-855 — only `errorno = 5`), so the empty text plus
    // the CLI's skip-emits-nothing rule makes the pair print EXACTLY ONCE.
    //
    // imports.c:163: `xsltDocDefaultLoader(URI, ...)` →
    // `xmlLoadExternalEntity(URI, NULL, pctxt)` → xsltproc's loader →
    // `xmlDefaultExternalEntityLoader` → `xmlResolveResourceFromCatalog`
    // (xmlIO.c:3852) with the road's ID NULL: a catalog hit replaces the URI the
    // loader opens, a miss keeps it. This road carries NO NONET bit
    // (XSLT_PARSE_OPTIONS, documents.c:400), so the hook runs ONCE here. The
    // failure rows below carry the ORIGINAL uri — imports.c:165-168 prints URI,
    // and the C loader warning prints xsltprocExternalEntityLoader's own URL.
    // The HOST document-LOADER hook (imports.c:163 → `xsltDocDefaultLoader` →
    // the host's callback): when a host installed one, IT loads the import and
    // the engine's file road in the None arm below never runs. The hook receives
    // the REQUESTED uri — catalog resolution is the host loader's own business
    // now — and XSLT_LOAD_STYLESHEET; a None answer is the load FAILURE
    // (imports.c:165-168's pair) with NO loader rows: the file road's warning
    // rows never run, because the host loader REPLACED it (documents.c:375-376's
    // shape — NULL, and nothing printed).
    // imports.c:149-161: after a refusal there is no "unable to load".
    if !crate::parse::parser::style_read_allowed(&uri, "xsl:import") {
        return Err(already_reported());
    }
    let (name, child): (String, Document) = match doc_loader {
        Some(hook) => match hook(&uri, crate::runtime::XSLT_LOAD_STYLESHEET, doc.origin) {
            Some(loaded) => {
                // The host document's OWN url is the cycle check's doc->URL
                // (imports.c:171), falling back to the requested uri when the
                // host stamped none.
                let name = loaded.url.clone().unwrap_or_else(|| uri.clone());
                (name, loaded)
            }
            None => {
                diags.push(diag_at(
                    doc,
                    node,
                    format!("xsl:import : unable to load {uri}"),
                ));
                return Err(already_reported());
            }
        },
        None => {
            // The road's id is NULL (imports.c:163 hands `xmlLoadExternalEntity(URI, NULL, ...)`).
            let crate::parse::parser::Opened {
                name,
                bytes,
                by_path,
            } = match crate::parse::parser::open_resource(Some(&uri), None, false) {
                Some(opened) => opened,
                None => {
                    record_loader_lines(doc, node, diags, &uri);
                    diags.push(diag_at(
                        doc,
                        node,
                        format!("xsl:import : unable to load {uri}"),
                    ));
                    return Err(already_reported());
                }
            };
            if by_path {
                record_first_try(doc, node, diags, &uri);
            }
            let read = ahead::take(&name, &bytes).map(Ok);
            let parse = || parse_at(&bytes, Some(&name), XSLT_PARSE_OPTIONS);
            let child = match read.unwrap_or_else(parse) {
                Ok(c) => c,
                Err(e) => {
                    // libxml2's `parser error :` block belongs to the LOAD, so its rows go into the
                    // sink AHEAD of the pair (the C's handler runs while `xmlLoadExternalEntity`
                    // parses). PROBED C2.
                    record_parse_block(doc, node, diags, &e);
                    diags.push(diag_at(
                        doc,
                        node,
                        format!("xsl:import : unable to load {uri}"),
                    ));
                    return Err(already_reported());
                }
            };
            (name, child)
        }
    };
    // The child compiles with the resolved URI as its document URL — the name the
    // loader opened — so its own imports resolve against the imported
    // file and the cycle check sees the whole chain (imports.c:171:
    // xsltParseStylesheetImportedDoc). An
    // imported doc is parsed as its OWN style (`xsltNewStylesheetInternal` starts
    // `forwards_compatible` at 0, xslt.c:780), so the parent's flag does NOT reach
    // it — pass `false`. Same for the extension URI table:
    // an imported style's `nsDefs` starts EMPTY (xslt.c:6565 → a fresh style), so
    // only its own root's tokens are registered — pass `&[]`. Same for the
    // exclusion stack: an imported style's `exclPrefixTab` starts
    // EMPTY (xslt.c:775 → a fresh style), so only its own root's hrefs are on its
    // stack — pass `&[]`.
    // The imported style is parsed COMPLETELY at the import
    // element's position (xslt.c:6165), so its lines keep the element's position
    // in front of their own — not appended behind the principal's.
    let before = diags.len();
    let prefix = node_path(doc, node);
    // The imported doc is parsed as a NEW style whose parent
    // is this one (imports.c:171 → xsltParseStylesheetImportedDoc →
    // xslt.c:6565): its level is its OWN URL with an EMPTY includes stack, and
    // the parent's chain rides on behind it (imports.c:99 `ancestor->parent`).
    let mut child_chain = Vec::with_capacity(chain.len() + 1);
    child_chain.push(CycleLevel::own(Some(name.clone())));
    child_chain.extend_from_slice(chain);
    // An imported doc is parsed as a FRESH style (imports.c:171
    // → xsltParseStylesheetImportedDoc), so its `extInfos` starts EMPTY — the
    // importer's registrations do NOT carry over.
    let r = Stylesheet::compile_inner(child, Outer::new(&child_chain, outer.hooks), diags);
    // Everything the imported doc's parse recorded (its own
    // top-level arms, its `xsl:include` lines, and its NESTED imports' lines —
    // `compile_inner` loads those recursively inside this range) increments the
    // IMPORTED style's `warnings`, not the principal's (imports.c:171 parses it
    // as a fresh style). Mark the range so the capi count skips them.
    for d in diags.iter_mut().skip(before) {
        d.imported = true;
    }
    stamp_nested(diags, before, &prefix);
    r.map(|mut style| {
        style.loaded_at = prefix;
        style
    })
}

/// Load one `xsl:include` element — `xsltParseStylesheetInclude`
/// (imports.c:204-285). The difference from [`load_import`]: an include parses
/// the included root INTO the SAME stylesheet (its templates/variables/keys
/// register directly, no precedence chain), so the child here is compiled only
/// to feed the arena merge and the artifact move
/// ([`Stylesheet::merge_includes_into_principal`]). Every failure is
/// `style->errors++` → the load fails (imports.c:219-241 + xslt.c:6715): a
/// missing `@href` (plain, no-namespace — `xmlGetNsProp(cur, "href", NULL)`,
/// imports.c:218), an unbuildable URI, an unreadable/unparseable file, or a
/// compile error inside the included stylesheet.
pub(super) fn load_include(
    doc: &Document,
    node: NodeId,
    outer: Outer,
    diags: &mut Vec<CompileDiag>,
) -> Result<Stylesheet, Error> {
    let (chain, doc_loader) = (outer.chain, outer.hooks.loader);
    // imports.c:218-223: `xmlGetNsProp(cur, "href", NULL)` reads
    // the NO-namespace attribute only, and the missing arm is
    // `xsltTransformError(NULL, style, cur, "xsl:include : missing href attribute")`
    // → the context line + the message, then `goto error`.
    let href = match plain_attr(doc, node, "href") {
        Some(h) => h.to_string(),
        None => {
            return Err(reject_at(
                doc,
                node,
                diags,
                "xsl:include : missing href attribute".to_string(),
            ));
        }
    };
    // imports.c:225-226 resolves @href against `xmlNodeGetBase(style->doc, cur)`
    // — the INCLUDE ELEMENT'S OWN xml:base chain (its ancestors, then the
    // document URL), NOT merely this style's document URL. A
    // `<xsl:include xml:base='sub/' href='inc.xsl'/>` must load `sub/inc.xsl`
    // (probe L1: the oracle prints the include's marker; we loaded `inc.xsl`).
    // The document-URL fallback of `node_base` IS chain[0] — every style's doc
    // is parsed with the resolved URI as its URL and compiled with the same
    // string as `base_uri` — so the no-xml:base shapes are unchanged. The cycle
    // check below keeps `chain`: `xsltCheckCycle` compares against
    // `ancestor->doc->URL` (imports.c:75/91), not against the resolved base.
    // xmlBuildURI returns NULL when the REFERENCE fails
    // xmlParseURIReference (uri-2.11.9.c:1925-1931 — the `goto done` is BEFORE
    // the scheme shortcut at :1932-1938 AND BEFORE the `xmlSaveUri(ref)` retry a
    // BASE failure takes at :1947-1951), and imports.c:227-230 then raises
    // `xsl:include : invalid URI reference` and the load FAILS. The base
    // validation inside build_uri covers only the BASE. Same charset question as
    // but a DIFFERENT site (this is not `DocumentFn::one`).
    // imports.c:227-231: the pair, then `goto error`.
    let base = doc.node_base(node);
    let Some(uri) = crate::parse::parser::build_uri(&href, base.as_deref()) else {
        return Err(reject_at(
            doc,
            node,
            diags,
            format!("xsl:include : invalid URI reference {href}"),
        ));
    };
    // imports.c:233-234, the same call for the include site,
    // walked against THIS style's own state: `chain[0].doc` is the document it
    // is parsing and `chain[0].includes` the documents it has included so far
    // (:84-97). The C's WORD depends on which list matched (:76 "imported",
    // :92 "included") and [`check_cycle`] now picks it the same way.
    check_cycle(doc, node, diags, &uri, chain)?;
    // The same candidate-name rule as `load_import`: the included
    // document carries the name the loader opened (SAX2.c:1007-1009).
    //
    // imports.c:237-241 is ONE arm for BOTH a missing file and a
    // file that does not PARSE (`xsltLoadStyleDocument` returns NULL either
    // way), and it records `xsl:include : unable to load <URI>` with NOTHING
    // else. So both Rust arms below record the same wording.
    //
    // `xsltLoadStyleDocument` hands the loader XSLT_PARSE_OPTIONS
    // (documents.c:400), so the READ failure arm records the loader rows BEFORE
    // the pair (the same shape as [`load_import`]); the PARSE failure arm leaves
    // none. NEITHER arm's Err carries text of its own — the pair is in the sink
    // and the CLI must not print it on top again (the C's CLI prints nothing at the end of a failed
    // compile,
    // xsltproc.c:850-855).
    //
    // The same hook as [`load_import`] (imports.c:236 →
    // documents.c:400 → xmlIO.c:3852, ID NULL, no NONET on this road): a catalog
    // hit replaces the URI the loader opens; the failure rows carry the ORIGINAL
    // uri (imports.c:237-241 prints URI).
    // The HOST document-LOADER hook (imports.c:236 → documents.c:449-450 →
    // `xsltDocDefaultLoader` → the host's callback): when a host installed one,
    // IT loads the include and the engine's file road in the None arm below never
    // runs. The hook receives the REQUESTED uri — catalog resolution is the host
    // loader's own business now — and XSLT_LOAD_STYLESHEET; a None answer is the
    // load FAILURE (imports.c:237-241's pair) with NO loader rows: the file road's
    // warning rows never run, because the host loader REPLACED it.
    // documents.c:421-434: a refused include is a failed load.
    if !crate::parse::parser::style_read_allowed(&uri, "xsltLoadStyleDocument") {
        diags.push(diag_at(
            doc,
            node,
            format!("xsl:include : unable to load {uri}"),
        ));
        return Err(already_reported());
    }
    let (name, child): (String, Document) = match doc_loader {
        Some(hook) => match hook(&uri, crate::runtime::XSLT_LOAD_STYLESHEET, doc.origin) {
            Some(loaded) => {
                // The host document's OWN url is the cycle check's doc->URL
                // (imports.c:252-253), falling back to the requested uri when the
                // host stamped none.
                let name = loaded.url.clone().unwrap_or_else(|| uri.clone());
                (name, loaded)
            }
            None => {
                diags.push(diag_at(
                    doc,
                    node,
                    format!("xsl:include : unable to load {uri}"),
                ));
                return Err(already_reported());
            }
        },
        None => {
            // The road's id is NULL (imports.c:236 hands `xmlLoadExternalEntity(URI, NULL, ...)`).
            let crate::parse::parser::Opened {
                name,
                bytes,
                by_path,
            } = match crate::parse::parser::open_resource(Some(&uri), None, false) {
                Some(opened) => opened,
                None => {
                    record_loader_lines(doc, node, diags, &uri);
                    diags.push(diag_at(
                        doc,
                        node,
                        format!("xsl:include : unable to load {uri}"),
                    ));
                    return Err(already_reported());
                }
            };
            if by_path {
                record_first_try(doc, node, diags, &uri);
            }
            let read = ahead::take(&name, &bytes).map(Ok);
            let parse = || parse_at(&bytes, Some(&name), XSLT_PARSE_OPTIONS);
            let child = match read.unwrap_or_else(parse) {
                Ok(c) => c,
                Err(e) => {
                    // The same block-ahead-of-the-pair rule as [`load_import`]
                    record_parse_block(doc, node, diags, &e);
                    diags.push(diag_at(
                        doc,
                        node,
                        format!("xsl:include : unable to load {uri}"),
                    ));
                    return Err(already_reported());
                }
            };
            (name, child)
        }
    };
    // The included root is parsed THROUGH the parent style (imports.c:265 →
    // xsltParseStylesheetProcess), so its unknown top-level elements are checked against the
    // PARENT's `forwards_compatible` (xslt.c:6246). Hand the parent's flag-at-this-position down so
    // the child's deferred check relaxes them when the parent (or an earlier include) already
    // declared a non-1.0/1.1 version. The parent's extension URI table rides along the
    // same way — the included tree is preprocessed THROUGH the parent style, so its
    // `xsltCheckExtURI` check sees the parent's (and earlier includes') URIs. The parent's
    // exclusion stack rides along the same way — the included root's hrefs are pushed onto the
    // PARENT's exclPrefixTab before the included tree's walk (xslt.c:6487), so its `decl_move` sees
    // the parent's (and earlier includes') accumulated exclusions. The same as [`load_import`] —
    // the included root is parsed INTO the principal at the include element's position
    // (xslt.c:6220), so its lines land there and nowhere else (probed: the judge answers the
    // include's pair FIRST).
    let before = diags.len();
    let prefix = node_path(doc, node);
    // An include is parsed THROUGH the parent style, so the child's chain REPLACES the top level
    // instead of prepending to it: `style->doc` becomes the included document (imports.c:252-253)
    // and the document is PUSHED onto the parent's includes stack (:255-256), both restored once
    // the include finishes (:268-269). The includer's OWN URL is therefore not in the child's chain
    // at all — which is why a mutual include is caught one level DEEPER, where the C's walk finds
    // it on the stack (probed: t1 → t1a → t1b → t1a answers `recursion detected on included URL
    // …/t1a.xsl` at t1b's element). Everything above the top level is untouched
    // (`ancestor->parent`, :99).
    let mut includes_sofar: Vec<Option<String>> = vec![Some(name.clone())];
    if let Some(top) = chain.first() {
        includes_sofar.extend_from_slice(&top.includes);
    }
    let mut child_chain = Vec::with_capacity(chain.len());
    child_chain.push(CycleLevel {
        doc: Some(name.clone()),
        includes: includes_sofar,
    });
    if chain.len() > 1 {
        child_chain.extend_from_slice(&chain[1..]);
    }
    let r = Stylesheet::compile_inner(
        child,
        Outer {
            chain: &child_chain,
            included: true,
            ..outer
        },
        diags,
    );
    stamp_nested(diags, before, &prefix);
    r.map(|mut style| {
        style.loaded_at = prefix;
        style
    })
}

/// Copy a global declaration and stamp the DOCUMENT it lives in — `Some(url)` for a declaration
/// folded in from an
/// `xsl:include`, `None` when it belongs to the declaring chain style itself.
pub(super) fn stamped_owner(g: &GlobalVar, url: Option<&str>) -> GlobalVar {
    let mut g = g.clone();
    if let Some(u) = url {
        g.owner_url = Some(u.to_string());
    }
    g
}
