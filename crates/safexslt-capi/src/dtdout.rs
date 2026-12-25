//! The DTD of a document that the library's own loader read, built with libxml2's
//! constructors: a host may look at `doc->intSubset`, ask for an entity or write the document.

use core::ffi::{CStr, c_int, c_void};
use std::collections::HashSet;

use safexslt::parse::dtd::{AttrDefault, AttrType, EntityDecl};
use safexslt::parse::subset::{Content, Declaration, Doctype, Occurs, Particle, ParticleKind};

use crate::copyout::{nul, opt_nul, px};
use crate::libxml2::{
    __xmlLastError, __xmlStructuredError, XML_EXTERNAL_GENERAL_PARSED_ENTITY,
    XML_EXTERNAL_GENERAL_UNPARSED_ENTITY, XML_EXTERNAL_PARAMETER_ENTITY,
    XML_INTERNAL_GENERAL_ENTITY, XML_INTERNAL_PARAMETER_ENTITY, XmlChar, XmlDoc, XmlDtd,
    XmlElementContent, XmlEnumeration, XmlError, XmlNode, xmlAddAttributeDecl, xmlAddChild,
    xmlAddDocEntity, xmlAddDtdEntity, xmlAddElementDecl, xmlAddNotationDecl, xmlCreateEnumeration,
    xmlCreateIntSubset, xmlFreeDocElementContent, xmlNewDocComment, xmlNewDocElementContent,
    xmlNewDocPI, xmlNewDtd, xmlResetLastError, xmlStrdup,
};

/// Build `doctype` at the end of what `doc` has so far. `external` are the public and system
/// id of the external subset, if that was loaded.
///
/// # Safety
///
/// `doc` is a live document without a DTD, and nobody else uses it.
pub(crate) unsafe fn build(
    doc: *mut XmlDoc,
    doctype: &Doctype,
    internal: &(Option<String>, Option<String>),
    external: Option<&(Option<String>, Option<String>)>,
) {
    let name = opt_nul(doctype.name.as_deref());
    // SAFETY: the contract above; libxml2 copies every string.
    unsafe {
        let _quiet = Quiet::here();
        let (public, system) = (
            opt_nul(internal.0.as_deref()),
            opt_nul(internal.1.as_deref()),
        );
        let dtd = xmlCreateIntSubset(doc, px(&name), px(&public), px(&system));
        if !dtd.is_null() {
            declare(doc, dtd, &doctype.internal, false);
        }
        if let Some((public, system)) = external {
            let (public, system) = (opt_nul(public.as_deref()), opt_nul(system.as_deref()));
            let dtd = xmlNewDtd(doc, px(&name), px(&public), px(&system));
            if !dtd.is_null() {
                declare(doc, dtd, &doctype.external, true);
            }
        }
    }
}

/// Keeps libxml2 silent while it lives: it complains about odd declarations (two IDs on one
/// element), but the parser has read this document already.
struct Quiet {
    handler: *mut c_void,
    last: XmlError,
}

impl Quiet {
    /// # Safety
    ///
    /// The value is dropped on the thread that made it.
    unsafe fn here() -> Self {
        unsafe extern "C" fn nothing(_: *mut c_void, _: *mut c_void) {}
        // SAFETY: both functions answer the address of this thread's variable. The record's
        // strings move into `last`, so libxml2 must find an empty one.
        unsafe {
            let last = core::ptr::read(__xmlLastError());
            core::ptr::write_bytes(__xmlLastError(), 0, 1);
            let handler = *__xmlStructuredError();
            *__xmlStructuredError() = nothing as *const () as *mut c_void;
            Quiet { handler, last }
        }
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        // SAFETY: as above; the record goes back where it came from.
        unsafe {
            *__xmlStructuredError() = self.handler;
            xmlResetLastError();
            core::ptr::copy_nonoverlapping(&self.last, __xmlLastError(), 1);
        }
    }
}

/// Add the declarations to `dtd`. The first one of a name wins, as in libxml2.
///
/// # Safety
///
/// `dtd` is the internal or external subset of the live `doc`.
unsafe fn declare(doc: *mut XmlDoc, dtd: *mut XmlDtd, all: &[Declaration], external: bool) {
    let mut elements = HashSet::new();
    let mut attributes = HashSet::new();
    let mut notations = HashSet::new();
    // SAFETY: the contract above; libxml2 copies every string it is given.
    unsafe {
        let add = |node: *mut XmlNode, line: u32| {
            if !node.is_null() {
                (*node).line = u16::try_from(line).unwrap_or(u16::MAX);
                xmlAddChild(dtd.cast::<XmlNode>(), node);
            }
        };
        for declaration in all {
            match declaration {
                Declaration::Element { name, content } => {
                    if elements.insert(name) {
                        declare_element(doc, dtd, name, content);
                    }
                }
                Declaration::Attribute {
                    element,
                    name,
                    prefix,
                    atype,
                    default,
                    value,
                } => {
                    if attributes.insert((element, name, prefix)) {
                        let (element, name) = (nul(element), nul(name));
                        let (prefix, value) =
                            (opt_nul(prefix.as_deref()), opt_nul(value.as_deref()));
                        let (atype, choices) = attribute_type(atype);
                        xmlAddAttributeDecl(
                            core::ptr::null_mut(),
                            dtd,
                            x(&element),
                            x(&name),
                            px(&prefix),
                            atype,
                            default_kind(default),
                            px(&value),
                            choices.cast::<c_void>(),
                        );
                    }
                }
                Declaration::Entity {
                    name,
                    decl,
                    raw,
                    system,
                } => declare_entity(doc, name, decl, (raw, system), external),
                Declaration::Notation {
                    name,
                    public,
                    system,
                } => {
                    if notations.insert(name) {
                        let (public, system) =
                            (opt_nul(public.as_deref()), opt_nul(system.as_deref()));
                        let none = core::ptr::null_mut();
                        xmlAddNotationDecl(none, dtd, x(&nul(name)), px(&public), px(&system));
                    }
                }
                Declaration::Comment(text, line) => {
                    add(xmlNewDocComment(doc, x(&nul(text))), *line);
                }
                Declaration::Pi(target, content, line) => {
                    let content = opt_nul(content.as_deref());
                    add(xmlNewDocPI(doc, x(&nul(target)), px(&content)), *line);
                }
            }
        }
    }
}

fn x(text: &CStr) -> *const XmlChar {
    text.as_ptr().cast::<XmlChar>()
}

/// # Safety
///
/// As [`declare`].
unsafe fn declare_element(doc: *mut XmlDoc, dtd: *mut XmlDtd, name: &str, content: &Content) {
    // SAFETY: the contract above. libxml2 copies the content model, ours is freed here.
    unsafe {
        // xmlElementTypeVal (tree.h:324-330).
        let (kind, model) = match content {
            Content::Empty => (1, core::ptr::null_mut()),
            Content::Any => (2, core::ptr::null_mut()),
            Content::Mixed(model) => (3, particle(doc, model)),
            Content::Children(model) => (4, particle(doc, model)),
        };
        xmlAddElementDecl(core::ptr::null_mut(), dtd, x(&nul(name)), kind, model);
        xmlFreeDocElementContent(doc, model);
    }
}

/// A content model as libxml2 keeps it: a group is a chain of pairs, `(a, (b, c))`.
///
/// # Safety
///
/// `doc` is live. The caller frees the answer.
unsafe fn particle(doc: *mut XmlDoc, model: &Particle) -> *mut XmlElementContent {
    // xmlElementContentType and xmlElementContentOccur (tree.h:280-297).
    let occurs = match model.occurs {
        Occurs::Once => 1,
        Occurs::Optional => 2,
        Occurs::Any => 3,
        Occurs::AtLeastOnce => 4,
    };
    let none = core::ptr::null();
    // SAFETY: the contract above; every part is new and gets one owner.
    unsafe {
        let whole = match &model.kind {
            ParticleKind::Pcdata => xmlNewDocElementContent(doc, none, 1),
            ParticleKind::Name(name) => xmlNewDocElementContent(doc, x(&nul(name)), 2),
            ParticleKind::Sequence(parts) | ParticleKind::Choice(parts) => {
                let kind = 3 + c_int::from(matches!(model.kind, ParticleKind::Choice(_)));
                let mut parts = parts.iter().rev();
                let Some(last) = parts.next() else {
                    return core::ptr::null_mut();
                };
                let mut chain = particle(doc, last);
                for part in parts {
                    let pair = xmlNewDocElementContent(doc, none, kind);
                    let first = particle(doc, part);
                    if pair.is_null() {
                        xmlFreeDocElementContent(doc, first);
                        continue;
                    }
                    (*pair).c1 = first;
                    (*pair).c2 = chain;
                    for child in [first, chain] {
                        if !child.is_null() {
                            (*child).parent = pair;
                        }
                    }
                    chain = pair;
                }
                chain
            }
        };
        if !whole.is_null() {
            (*whole).ocur = occurs;
        }
        whole
    }
}

/// `xmlAttributeType` (tree.h:203-214) and the list of allowed values, which the caller owns.
fn attribute_type(atype: &AttrType) -> (c_int, *mut XmlEnumeration) {
    let (kind, choices) = match atype {
        AttrType::CData => (1, None),
        AttrType::Id => (2, None),
        AttrType::IdRef => (3, None),
        AttrType::IdRefs => (4, None),
        AttrType::Entity => (5, None),
        AttrType::Entities => (6, None),
        AttrType::Nmtoken => (7, None),
        AttrType::Nmtokens => (8, None),
        AttrType::Enumerated(choices) => (9, Some(choices)),
        AttrType::Notation(choices) => (10, Some(choices)),
    };
    let mut first: *mut XmlEnumeration = core::ptr::null_mut();
    for choice in choices.into_iter().flatten().rev() {
        // SAFETY: libxml2 copies the name; the new item gets the rest of the list.
        unsafe {
            let item = xmlCreateEnumeration(x(&nul(choice)));
            if !item.is_null() {
                (*item).next = first;
                first = item;
            }
        }
    }
    (kind, first)
}

/// `xmlAttributeDefault` (tree.h:223-228).
fn default_kind(default: &AttrDefault) -> c_int {
    match default {
        AttrDefault::Default(_) => 1,
        AttrDefault::Required => 2,
        AttrDefault::Implied => 3,
        AttrDefault::Fixed(_) => 4,
    }
}

/// `xmlSAX2EntityDecl` (SAX2.c:628-683). `written` is the value and the system id as they
/// stand in the document.
///
/// # Safety
///
/// `doc` is live and has the subset the entity goes to.
unsafe fn declare_entity(
    doc: *mut XmlDoc,
    name: &str,
    decl: &EntityDecl,
    written: (&Option<String>, &Option<String>),
    external: bool,
) {
    let (kind, public, uri, content) = match decl {
        EntityDecl::InternalGeneral(text) => {
            (XML_INTERNAL_GENERAL_ENTITY, &None, &None, Some(text))
        }
        EntityDecl::InternalParameter(text) => {
            (XML_INTERNAL_PARAMETER_ENTITY, &None, &None, Some(text))
        }
        EntityDecl::ExternalGeneralParsed { uri, public, .. } => {
            (XML_EXTERNAL_GENERAL_PARSED_ENTITY, public, uri, None)
        }
        EntityDecl::ExternalGeneralUnparsed {
            uri,
            public,
            notation,
            ..
        } => (
            XML_EXTERNAL_GENERAL_UNPARSED_ENTITY,
            public,
            uri,
            Some(notation),
        ),
        EntityDecl::ExternalParameter { uri, public } => {
            (XML_EXTERNAL_PARAMETER_ENTITY, public, uri, None)
        }
    };
    let add = if external {
        xmlAddDtdEntity
    } else {
        xmlAddDocEntity
    };
    let (raw, system) = written;
    let (public, system) = (opt_nul(public.as_deref()), opt_nul(system.as_deref()));
    let content = opt_nul(content.map(String::as_str));
    // SAFETY: the contract above. A second declaration of a name answers NULL. libxml2 frees
    // `URI` and `orig` with the entity (entities.c:139-144).
    unsafe {
        let entity = add(
            doc,
            x(&nul(name)),
            kind,
            px(&public),
            px(&system),
            px(&content),
        );
        if !entity.is_null() {
            if let Some(uri) = opt_nul(uri.as_deref()) {
                (*entity).URI = xmlStrdup(x(&uri));
            }
            if let Some(raw) = opt_nul(raw.as_deref()) {
                (*entity).orig = xmlStrdup(x(&raw));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::libxml2::{XmlEntity, xmlFreeDoc, xmlGetDtdAttrDesc, xmlHashLookup2, xmlNewDoc};

    #[test]
    fn a_doctype_comes_back_as_libxml2_builds_it() {
        let text = "<!DOCTYPE d [<!ELEMENT d (a,b,c)*><!--c--><!ATTLIST d i ID #IMPLIED j ID #IMPLIED \
            k (x|y) 'x' k CDATA #IMPLIED><!ENTITY e 'A&#66;'><!ENTITY e 'late'>]><d/>";
        let parsed = safexslt::parse::parser::parse(text.as_bytes()).unwrap();
        let doctype = parsed.prolog.as_ref().unwrap().doctype.clone().unwrap();
        // SAFETY: a fresh document, freed at the end.
        unsafe {
            let doc = xmlNewDoc(x(c"1.0"));
            build(doc, &doctype, &(None, Some("s.dtd".to_string())), None);
            let dtd = (*doc).intSubset;
            assert_eq!(CStr::from_ptr((*dtd).SystemID.cast()), c"s.dtd");
            assert!((*doc).extSubset.is_null());
            let mut kinds = Vec::new();
            let mut node = (*dtd).children;
            while !node.is_null() {
                kinds.push((*node).type_);
                node = (*node).next;
            }
            assert_eq!(kinds, [15, 8, 16, 16, 16, 17]);
            let entity = xmlHashLookup2((*dtd).entities, x(c"e"), core::ptr::null());
            let entity = entity.cast::<XmlEntity>();
            assert_eq!(CStr::from_ptr((*entity).content.cast()), c"AB");
            assert_eq!(CStr::from_ptr((*entity).orig.cast()), c"A&#66;");
            let k = xmlGetDtdAttrDesc(dtd, x(c"d"), x(c"k"));
            assert_eq!(((*k).atype, (*k).def), (9, 1));
            let choice = (*k).tree.cast::<XmlEnumeration>();
            assert_eq!(CStr::from_ptr((*choice).name.cast()), c"x");
            assert!(!(*choice).next.is_null());
            xmlFreeDoc(doc);
        }
    }
}
