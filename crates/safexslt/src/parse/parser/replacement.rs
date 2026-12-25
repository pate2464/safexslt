//! The text of a general entity as part of the content (`xmlParseReference`, parser.c:7072).
//!
//! libxml2 reads the text once, at the first reference to it, with a parser context of its own.
//! Every later reference gets a copy of the nodes. So a mistake in the text is reported once, with
//! its place in that text, and the elements in it don't see the namespaces of the document the way
//! elements of the document do ([`Parser::binding`]).

use super::entities::entity_limit;
use super::*;
use crate::tree::{NodeId, NodeKind};

const TEXT_LOOP: &str = "Detected an entity reference loop";

/// What a parser context of libxml2 starts afresh with when it reads the text of an entity.
pub(super) struct Context {
    /// The name of the input in messages: `None` for the document, and in the text of an entity
    /// the file it is from, if any.
    pub(super) entity_file: Option<Option<String>>,
    /// `!ctxt->wellFormed`
    pub(super) broken: bool,
    /// The elements that libxml2 thinks are open since the first fatal error (`ctxt->node`). No tree
    /// is built after it, so it neither enters nor leaves one any more. Only a start tag without
    /// an end still takes one away, though it was never entered (parser.c:10095): -1 is possible.
    pub(super) entered: i64,
    /// `ctxt->errNo`, our code for it; empty before the first error.
    pub(super) last_error: &'static str,
    /// `ctxt->linenumbers`: false in the text of an internal entity, where nodes have no line.
    pub(super) has_lines: bool,
    /// `XML_SKIP_IDS`: ids don't count while the text of an internal entity is read.
    pub(super) skips_ids: bool,
    /// From here on the declarations in [`Parser::ns_stack`] are known.
    pub(super) ns_known: usize,
    /// From here on they are in the tree that is being built, so that names can be bound to them.
    pub(super) ns_bindable: usize,
    /// `ctxt->sizeentcopy`: what the references read here have expanded to.
    pub(super) expanded: u64,
    /// `ctxt->sizeentities`: the size of the external entities read here, which counts as input.
    pub(super) external_size: u64,
    /// The size of the parameter entities that were put into the input.
    pub(super) spliced: u64,
}

impl Context {
    /// The one of the document itself.
    pub(super) fn of_document() -> Context {
        Context {
            entity_file: None,
            broken: false,
            entered: 0,
            last_error: "",
            has_lines: true,
            skips_ids: false,
            ns_known: 0,
            ns_bindable: 0,
            expanded: 0,
            external_size: 0,
            spliced: 0,
        }
    }
}

/// The text with the reference, put aside while the text of the entity is read.
pub(super) struct Waiting {
    /// The entity being read (`XML_ENT_EXPANDING`).
    name: String,
    context: Context,
    input: Vec<char>,
    pos: usize,
    line_anchor: usize,
    line_base: u32,
    expanded_text: Vec<std::ops::Range<usize>>,
    file_place: Option<pieces::FilePlace>,
    /// How many elements are open around the reference.
    pub(super) open: usize,
    declarations: usize,
}

/// The nodes that the first reference to an entity left in the tree.
#[derive(Clone, Copy)]
pub(super) struct EntityNodes {
    parent: NodeId,
    /// The range among the children of `parent`.
    first: usize,
    end: usize,
    /// How much of the first node, a text, was there before.
    before: usize,
    /// The length of the last node if it is a text, which may have grown since.
    length: usize,
    /// What one more copy costs (`ent->expandedSize`).
    size: u64,
}

/// What the name of an element or attribute is bound to.
pub(super) enum Binding {
    To(NodeId),
    /// Nobody declared the prefix, or there is no default namespace.
    Nothing,
    /// The declaration is outside of the entity whose text is being read.
    OutOfReach,
}

/// Whether libxml2 gives this error the number that stops the document as well as the entity.
fn stops_all(code: &str) -> bool {
    code == "ENTITY_LOOP" || code.starts_with("RESOURCE_LIMIT: Maximum entity")
}

impl Parser {
    /// True in the text of a general entity.
    pub(super) fn in_entity_content(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The declaration for a prefix, which is empty for the default namespace.
    ///
    /// The parser knows the declarations around a reference to an internal entity
    /// (`xmlGetNamespace`), but the tree it builds for the text is not part of the document yet,
    /// so that `xmlSearchNs` doesn't find them there (SAX2.c:2360). In the text of an external
    /// entity they are not even known.
    pub(super) fn binding(&self, prefix: &str) -> Binding {
        let known = self.ns_stack.iter().enumerate().skip(self.context.ns_known);
        let Some((at, (_, decl))) = known.rev().find(|(_, (p, _))| p == prefix) else {
            return Binding::Nothing;
        };
        let empty = || {
            self.doc
                .get(*decl)
                .value
                .as_deref()
                .unwrap_or("")
                .is_empty()
        };
        if prefix.is_empty() && empty() {
            Binding::Nothing
        } else if at < self.context.ns_bindable {
            Binding::OutOfReach
        } else {
            Binding::To(*decl)
        }
    }

    /// SAX2.c:2360-2385: an element whose namespace is out of reach has none. It gets a
    /// declaration without a namespace instead.
    pub(super) fn declare_unbound(&mut self, elem: NodeId, prefix: &str, pos: usize) {
        self.doc.add_unbound_namespace(elem, prefix);
        if self.is_broken() {
            return;
        }
        let msg = match prefix {
            "" => "Namespace default prefix was not found".to_string(),
            p => format!("Namespace prefix {p} was not found"),
        };
        self.push_diag(ParseDiag {
            code: "NS_ERR_UNDEFINED_NAMESPACE",
            msg,
            pos,
            at: pos,
            blank_after_msg: false,
            head: "namespace warning".into(),
            fatal: false,
            names: [
                Some(prefix.to_owned()).filter(|p| !p.is_empty()),
                None,
                None,
            ],
            number: 0,
            place: None,
        });
    }

    /// A reference to a declared general entity in the content. After an error nothing is
    /// expanded any more (parser.c:7119).
    pub(super) fn expand_entity(&mut self, name: &str, entity: EntityDecl) -> Result<(), Error> {
        if self.opts.alone {
            return Ok(());
        }
        let nodes = self.entity_nodes.get(name).copied();
        match nodes {
            Some(nodes) if nodes.first < nodes.end => {
                self.charge(nodes.size)?;
                let copies = self.copy_entity(nodes);
                self.register_ids_of_entity(name, copies);
                return Ok(());
            }
            None if self.waiting.iter().any(|w| w.name == name) => {
                return Err(self.give_up("ENTITY_LOOP", TEXT_LOOP));
            }
            // One without content is read again each time (parser.c:7288-7330).
            _ => {}
        }
        // The size of what the references before this one expanded to.
        let earlier = std::mem::take(&mut self.context.expanded);
        let external_size = self.context.external_size;
        let read = match entity {
            EntityDecl::InternalGeneral(text) => {
                self.check_nesting()?;
                self.read_entity(name, text.chars().collect(), None)
            }
            EntityDecl::ExternalGeneralParsed { uri, public, .. } => {
                self.read_external(name, uri, public)
            }
            _ => Ok(None),
        }?;
        if nodes.is_some() {
            self.context.external_size = external_size;
        }
        let size = self.context.expanded;
        self.context.expanded = earlier.saturating_add(size);
        self.charge(0)?;
        match read {
            Some(nodes) => {
                self.entity_nodes
                    .insert(name.to_string(), EntityNodes { size, ..nodes });
                self.register_ids_of_entity(name, nodes);
                Ok(())
            }
            None => {
                let msg = format!("Entity '{name}' failed to parse");
                self.carry_on_named("UNDECLARED_ENTITY", msg, Some(name), 0)
            }
        }
    }

    /// The depth of `ctxt->depth`, checked before the text is looked at.
    fn check_nesting(&mut self) -> Result<(), Error> {
        if self.waiting.len() >= entity_limit(self.opts.huge) {
            return Err(self.give_up(
                "RESOURCE_LIMIT: Maximum entity nesting depth exceeded",
                "Maximum entity nesting depth exceeded",
            ));
        }
        Ok(())
    }

    /// `xmlParseExternalEntityPrivate` (parser.c:12632). A file that can't be loaded is a warning,
    /// and the reference stands for nothing.
    fn read_external(
        &mut self,
        name: &str,
        uri: Option<String>,
        public: Option<String>,
    ) -> Result<Option<EntityNodes>, Error> {
        self.check_nesting()?;
        if uri.is_none() && public.is_none() {
            return Ok(None);
        }
        let uri = uri.map(|uri| super::open::not_stdin(&uri).to_string());
        // A catalog can name another file, also by the public id alone.
        let loaded = load_resource(uri.as_deref(), public.as_deref(), self.opts.nonet)?;
        let Some((opened, text)) = loaded else {
            self.warn_entity_not_loaded(uri.as_deref(), public.as_deref());
            return Ok(Some(self.next_nodes()));
        };
        self.read_entity(name, text.chars().collect(), Some(opened))
    }

    /// The place in the tree where the next nodes go, as an empty range.
    fn next_nodes(&self) -> EntityNodes {
        let parent = self.current_parent();
        let children = self.doc.children(parent);
        EntityNodes {
            parent,
            first: children.len(),
            end: children.len(),
            before: 0,
            length: children.last().map_or(0, |last| self.text_length(*last)),
            size: 0,
        }
    }

    /// An entity may begin with text that continues the text before the reference, which had this length.
    fn with_text_before(&self, nodes: &mut EntityNodes, length: usize) {
        if let Some(last) = nodes.first.checked_sub(1) {
            let text = self.doc.children(nodes.parent)[last];
            // An empty CDATA section leaves a text of length 0 behind.
            if self.text_length(text) > length {
                (nodes.first, nodes.before) = (last, length);
            }
        }
    }

    /// The length of a text node, 0 for others.
    fn text_length(&self, node: NodeId) -> usize {
        let node = self.doc.get(node);
        match (node.kind, &node.value) {
            (NodeKind::Text, Some(text)) => text.len(),
            _ => 0,
        }
    }

    /// Read the text of an entity as content into the tree. `None`: it is not well-formed.
    fn read_entity(
        &mut self,
        name: &str,
        text: Vec<char>,
        file: Option<String>,
    ) -> Result<Option<EntityNodes>, Error> {
        let external = file.is_some();
        let from = self.next_nodes();
        let in_document = !self.in_entity_content();
        self.count_text_from_here();
        self.enter_entity(name, text, file);
        let result = self.read_entity_text(external && in_document, external);
        let read = self.pos as u64;
        let child = self.leave_entity();
        self.count_text_from_here();
        let size = read.saturating_add(child.expanded);
        self.context.expanded = self.context.expanded.saturating_add(size);
        if external {
            let size = read.saturating_add(child.external_size);
            self.context.external_size = self.context.external_size.saturating_add(size);
        }
        if let Err(error) = result {
            if !child.broken || stops_all(child.last_error) {
                return Err(error);
            }
        }
        if child.broken {
            return Ok(None);
        }
        let children = self.doc.children(from.parent);
        let mut nodes = EntityNodes {
            end: children.len(),
            length: children.last().map_or(0, |last| self.text_length(*last)),
            ..from
        };
        self.with_text_before(&mut nodes, from.length);
        Ok(Some(nodes))
    }

    /// The part of `xmlParseExternalEntityPrivate` and `xmlParseBalancedChunkMemoryInternal`
    /// (parser.c:12926) that the context of the entity does. An error means that it was halted.
    fn read_entity_text(&mut self, in_document: bool, external: bool) -> Result<(), Error> {
        if external && self.peek_is("<?xml") && self.peek_at(5).is_some_and(is_blank) {
            let version = self.parse_text_decl()?;
            // The text of an entity has no version to compare with.
            if in_document && self.doc_version == "1.0" && version != "1.0" {
                let msg = "Version mismatch between document and entity".to_string();
                self.carry_on("VERSION_MISMATCH", msg)?;
            }
        }
        let result = self.parse_content();
        if result.is_err() && !self.context.last_error.starts_with("TAG_NOT_FINISHED") {
            return result;
        }
        let msg = "chunk is not well balanced";
        if self.peek_is("</") {
            self.carry_on("NOT_WELL_BALANCED", msg.to_string())?;
        }
        if self.context.entered != 0 {
            self.carry_on("NOT_WELL_BALANCED", msg.to_string())?;
        }
        Ok(())
    }

    fn enter_entity(&mut self, name: &str, text: Vec<char>, file: Option<String>) {
        // Their source lines are still at hand only now.
        self.settle_places();
        let declarations = self.ns_stack.len();
        let outer = &self.context;
        let external = file.is_some();
        let context = Context {
            has_lines: external && outer.has_lines,
            skips_ids: !external || outer.skips_ids,
            ns_known: if external {
                declarations
            } else {
                outer.ns_known
            },
            ns_bindable: declarations,
            entity_file: Some(file),
            ..Context::of_document()
        };
        self.limit = text.len();
        let place = external
            .then(|| pieces::FilePlace::of_entity(&text))
            .flatten();
        self.waiting.push(Waiting {
            name: name.to_string(),
            context: std::mem::replace(&mut self.context, context),
            input: std::mem::replace(&mut self.input, text),
            pos: std::mem::take(&mut self.pos),
            line_anchor: std::mem::take(&mut self.line_anchor),
            line_base: std::mem::replace(&mut self.line_base, 1),
            expanded_text: std::mem::take(&mut self.expanded_text),
            file_place: std::mem::replace(&mut self.file_place, place),
            open: self.open.len(),
            declarations,
        });
    }

    /// Go back to the text with the reference. The answer is the context that has ended.
    fn leave_entity(&mut self) -> Context {
        let Some(outer) = self.waiting.pop() else {
            return Context::of_document();
        };
        self.input = outer.input;
        self.limit = self.input.len();
        self.pos = outer.pos;
        self.line_anchor = outer.line_anchor;
        self.line_base = outer.line_base;
        self.expanded_text = outer.expanded_text;
        self.file_place = outer.file_place;
        self.open.truncate(outer.open);
        self.ns_stack.truncate(outer.declarations);
        std::mem::replace(&mut self.context, outer.context)
    }

    /// Put another copy of the nodes of an entity into the tree. The answer is where it is.
    fn copy_entity(&mut self, nodes: EntityNodes) -> EntityNodes {
        let parent = self.current_parent();
        let from = self.next_nodes();
        for at in nodes.first..nodes.end {
            let source = self.doc.children(nodes.parent)[at];
            if self.doc.get(source).kind != NodeKind::Text {
                self.doc.copy_within(source, parent);
                continue;
            }
            let text = self.doc.get(source).value.as_deref().unwrap_or("");
            let start = if at == nodes.first { nodes.before } else { 0 };
            let end = if at + 1 == nodes.end {
                nodes.length
            } else {
                text.len()
            };
            let text = text[start..end].to_string();
            self.doc.push_text_owned(parent, text);
        }
        let end = self.doc.children(parent).len();
        let mut placed = EntityNodes { end, ..from };
        self.with_text_before(&mut placed, from.length);
        placed
    }

    /// Register the ids of an entity whose nodes were `placed` in the document.
    ///
    /// The parser of an entity registers none itself, unless it reads a file. But a reference puts the nodes that belong
    /// to the entity into the document, and the entity gets a copy of them (parser.c:7431-7462). Copying registers ids,
    /// without a word about a second one, if the document has ids already (tree.c:4190-4202). So `id()` finds an element
    /// of the copy, whose parent is no element. At the next reference this copy goes into the document in its turn.
    fn register_ids_of_entity(&mut self, name: &str, placed: EntityNodes) {
        if safexslt_xpath::mode::fixed() {
            // The elements in the document are the ones to find.
            let nodes = self.doc.children(placed.parent)[placed.first..placed.end].to_vec();
            for (node, attr) in self.attributes_below(nodes) {
                self.register_id_ref(node, attr, None);
            }
            return;
        }
        if self.doc.ids.is_empty() {
            return;
        }
        let nodes = self.doc.children(placed.parent)[placed.first..placed.end].to_vec();
        let from = self.attributes_below(nodes.clone());
        if self.dtd.attr_decls.is_empty()
            && !from.iter().any(|(_, a)| self.doc.get(*a).name == "id")
        {
            return;
        }
        if let Some(owned) = self.entity_ids.get_mut(name).map(std::mem::take) {
            for (attr, (_, new)) in owned.into_iter().zip(from) {
                let value = self.doc.get(attr).value.clone().unwrap_or_default();
                if let Some(found) = self.doc.ids.get_mut(&value) {
                    if *found == attr {
                        *found = new;
                    }
                }
            }
            return;
        }
        let known = self.doc.ids.len();
        let copies = self.doc.copy_for_entity(&nodes);
        let copied = self.attributes_below(copies);
        for &(node, attr) in &copied {
            self.register_id_ref(node, attr, None);
        }
        // Ids that all belong to other elements stay there.
        let owned = if self.doc.ids.len() > known {
            copied.into_iter().map(|(_, attr)| attr).collect()
        } else {
            Vec::new()
        };
        self.entity_ids.insert(name.to_string(), owned);
    }

    /// All attributes in these subtrees in document order, each with its element.
    fn attributes_below(&self, mut left: Vec<NodeId>) -> Vec<(NodeId, NodeId)> {
        let mut found = Vec::new();
        left.reverse();
        while let Some(node) = left.pop() {
            found.extend(self.doc.attributes(node).iter().map(|attr| (node, *attr)));
            left.extend(self.doc.children(node).iter().rev());
        }
        found
    }
}
