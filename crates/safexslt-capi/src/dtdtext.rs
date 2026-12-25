//! The text of a DTD that a host's document has: `xmlDtdDumpOutput` (xmlsave.c:665-711) and the declarations that it
//! writes with valid.c and entities.c.

use core::ffi::{CStr, c_int, c_void};

use safexslt::serialize::write_quoted;

use crate::libxml2::{
    XML_ATTRIBUTE_DECL, XML_COMMENT_NODE, XML_ELEMENT_DECL, XML_ENTITY_DECL,
    XML_EXTERNAL_GENERAL_PARSED_ENTITY, XML_EXTERNAL_GENERAL_UNPARSED_ENTITY,
    XML_EXTERNAL_PARAMETER_ENTITY, XML_INTERNAL_GENERAL_ENTITY, XML_INTERNAL_PARAMETER_ENTITY,
    XML_PI_NODE, XmlAttrDecl, XmlChar, XmlDtd, XmlElementContent, XmlElementDecl, XmlEntity,
    XmlEnumeration, XmlNotation, xmlHashScan,
};

/// `_xmlElementContent.type`: `XML_ELEMENT_CONTENT_PCDATA`, `_ELEMENT`, `_SEQ` and `_OR` (tree.h:283-288).
const CONTENT_PCDATA: c_int = 1;
const CONTENT_ELEMENT: c_int = 2;
const CONTENT_SEQ: c_int = 3;
const CONTENT_OR: c_int = 4;
/// `XML_ELEMENT_CONTENT_ONCE` (tree.h:291).
const ONCE: c_int = 1;
/// `XML_ATTRIBUTE_ENUMERATION` and `XML_ATTRIBUTE_NOTATION` (tree.h:211-212).
const ENUMERATION: c_int = 9;
const NOTATION: c_int = 10;

/// The text of `dtd`, from `<!DOCTYPE` to `>`.
///
/// # Safety
///
/// `dtd` is live.
pub(crate) unsafe fn dtd_text(dtd: *const XmlDtd) -> String {
    let mut out = Text::default();
    // SAFETY: the contract above; libxml2 keeps the declarations of a DTD with it.
    unsafe {
        let dtd = &*dtd;
        out.push("<!DOCTYPE ");
        out.chars(dtd.name);
        out.ids(dtd.ExternalID, dtd.SystemID);
        let tables = [
            dtd.entities,
            dtd.elements,
            dtd.attributes,
            dtd.notations,
            dtd.pentities,
        ];
        if tables.iter().all(|table| table.is_null()) {
            out.push(">");
            return out.finish();
        }
        out.push(" [\n");
        // The notations are not among the children. Only the internal subset has them written.
        let internal = dtd.doc.is_null() || core::ptr::eq((*dtd.doc).intSubset, dtd);
        if !dtd.notations.is_null() && internal {
            let data = (&raw mut out).cast::<c_void>();
            xmlHashScan(dtd.notations, Some(notation), data);
        }
        let mut child = dtd.children;
        while !child.is_null() {
            match (*child).type_ {
                XML_ELEMENT_DECL => out.element(&*child.cast::<XmlElementDecl>()),
                XML_ATTRIBUTE_DECL => out.attribute(&*child.cast::<XmlAttrDecl>()),
                XML_ENTITY_DECL => out.entity(&*child.cast::<XmlEntity>()),
                XML_PI_NODE => {
                    out.push("<?");
                    out.chars((*child).name);
                    if !(*child).content.is_null() {
                        out.push(" ");
                        out.chars((*child).content);
                    }
                    out.push("?>");
                }
                XML_COMMENT_NODE if !(*child).content.is_null() => {
                    out.push("<!--");
                    out.chars((*child).content);
                    out.push("-->");
                }
                _ => {}
            }
            child = (*child).next;
        }
        out.push("]>");
    }
    out.finish()
}

/// `xmlDumpNotationDecl` (valid.c:2528-2546), called for each notation.
///
/// # Safety
///
/// `payload` is an `xmlNotation` and `data` a [`Text`] that nobody else uses.
unsafe extern "C" fn notation(payload: *mut c_void, data: *mut c_void, _name: *const XmlChar) {
    // SAFETY: the contract above.
    unsafe {
        let out = &mut *data.cast::<Text>();
        let notation = &*payload.cast::<XmlNotation>();
        out.push("<!NOTATION ");
        out.chars(notation.name);
        if notation.PublicID.is_null() {
            out.push(" SYSTEM ");
            out.quoted(notation.SystemID);
        } else {
            out.push(" PUBLIC ");
            out.quoted(notation.PublicID);
            if !notation.SystemID.is_null() {
                out.push(" ");
                out.quoted(notation.SystemID);
            }
        }
        out.push(" >\n");
    }
}

/// The text so far. Every string that its functions get is NULL or a live C string.
#[derive(Default)]
struct Text(Vec<u8>);

impl Text {
    fn finish(self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }

    fn push(&mut self, text: &str) {
        self.0.extend_from_slice(text.as_bytes());
    }

    unsafe fn chars(&mut self, text: *const XmlChar) {
        if !text.is_null() {
            // SAFETY: see the type.
            let text = unsafe { CStr::from_ptr(text.cast()) };
            self.0.extend_from_slice(text.to_bytes());
        }
    }

    /// A string in quotes, `""` for NULL (`xmlBufWriteQuotedString`).
    unsafe fn quoted(&mut self, text: *const XmlChar) {
        let mut part = Text::default();
        // SAFETY: see the type.
        unsafe { part.chars(text) };
        write_quoted(&mut self.0, &part.finish());
    }

    /// The public and the system id of a DTD or an entity.
    unsafe fn ids(&mut self, public: *const XmlChar, system: *const XmlChar) {
        // SAFETY: see the type.
        unsafe {
            if !public.is_null() {
                self.push(" PUBLIC ");
                self.quoted(public);
                self.push(" ");
                self.quoted(system);
            } else if !system.is_null() {
                self.push(" SYSTEM ");
                self.quoted(system);
            }
        }
    }

    /// A name with its prefix.
    unsafe fn name(&mut self, prefix: *const XmlChar, name: *const XmlChar) {
        // SAFETY: see the type.
        unsafe {
            if !prefix.is_null() {
                self.chars(prefix);
                self.push(":");
            }
            self.chars(name);
        }
    }

    /// `xmlDumpElementDecl` (valid.c:1701-1754).
    unsafe fn element(&mut self, element: &XmlElementDecl) {
        // `XML_ELEMENT_TYPE_EMPTY`, `_ANY`, `_MIXED` and `_ELEMENT` (tree.h:271-275).
        if !(1..=4).contains(&element.etype) {
            return;
        }
        self.push("<!ELEMENT ");
        // SAFETY: a declaration of a live DTD.
        unsafe {
            self.name(element.prefix, element.name);
            match element.etype {
                1 => self.push(" EMPTY"),
                2 => self.push(" ANY"),
                _ => {
                    self.push(" ");
                    self.content(element.content);
                }
            }
        }
        self.push(">\n");
    }

    fn occurs(&mut self, content: &XmlElementContent) {
        self.push(match content.ocur {
            2 => "?",
            3 => "*",
            4 => "+",
            _ => "",
        });
    }

    /// `xmlDumpElementContent` (valid.c:1188-1257): a walk through the parents, as deep as the model is.
    unsafe fn content(&mut self, content: *const XmlElementContent) {
        if content.is_null() {
            return;
        }
        // SAFETY: the parts of a model point at each other.
        unsafe {
            let grouped = |part: &XmlElementContent| {
                matches!(part.type_, CONTENT_SEQ | CONTENT_OR)
                    && !part.parent.is_null()
                    && (part.type_ != (*part.parent).type_ || part.ocur != ONCE)
            };
            self.push("(");
            let mut cur = content;
            loop {
                if cur.is_null() {
                    return;
                }
                let part = &*cur;
                match part.type_ {
                    CONTENT_PCDATA => self.push("#PCDATA"),
                    CONTENT_ELEMENT => self.name(part.prefix, part.name),
                    CONTENT_SEQ | CONTENT_OR => {
                        if cur != content && grouped(part) {
                            self.push("(");
                        }
                        cur = part.c1;
                        continue;
                    }
                    _ => {}
                }
                while cur != content {
                    let part = &*cur;
                    if part.parent.is_null() {
                        return;
                    }
                    if grouped(part) {
                        self.push(")");
                    }
                    self.occurs(part);
                    let parent = &*part.parent;
                    if core::ptr::eq(cur, parent.c1) {
                        self.push(match parent.type_ {
                            CONTENT_SEQ => " , ",
                            CONTENT_OR => " | ",
                            _ => "",
                        });
                        cur = parent.c2;
                        break;
                    }
                    cur = part.parent;
                }
                if cur == content {
                    break;
                }
            }
            self.push(")");
            self.occurs(&*content);
        }
    }

    /// `xmlDumpAttributeDecl` (valid.c:2252-2326).
    unsafe fn attribute(&mut self, attribute: &XmlAttrDecl) {
        // SAFETY: a declaration of a live DTD.
        unsafe {
            self.push("<!ATTLIST ");
            self.chars(attribute.elem);
            self.push(" ");
            self.name(attribute.prefix, attribute.name);
            self.push(match attribute.atype {
                1 => " CDATA",
                2 => " ID",
                3 => " IDREF",
                4 => " IDREFS",
                5 => " ENTITY",
                6 => " ENTITIES",
                7 => " NMTOKEN",
                8 => " NMTOKENS",
                ENUMERATION => " (",
                NOTATION => " NOTATION (",
                _ => "",
            });
            if matches!(attribute.atype, ENUMERATION | NOTATION) {
                let mut value = attribute.tree.cast::<XmlEnumeration>();
                while !value.is_null() {
                    self.chars((*value).name);
                    value = (*value).next;
                    self.push(if value.is_null() { ")" } else { " | " });
                }
            }
            self.push(match attribute.def {
                2 => " #REQUIRED",
                3 => " #IMPLIED",
                4 => " #FIXED",
                _ => "",
            });
            if !attribute.defaultValue.is_null() {
                self.push(" ");
                self.quoted(attribute.defaultValue);
            }
            self.push(">\n");
        }
    }

    /// `xmlDumpEntityDecl` (entities.c).
    unsafe fn entity(&mut self, entity: &XmlEntity) {
        // SAFETY: a declaration of a live DTD.
        unsafe {
            let internal = match entity.etype {
                XML_INTERNAL_GENERAL_ENTITY | XML_INTERNAL_PARAMETER_ENTITY => true,
                XML_EXTERNAL_GENERAL_PARSED_ENTITY
                | XML_EXTERNAL_GENERAL_UNPARSED_ENTITY
                | XML_EXTERNAL_PARAMETER_ENTITY => false,
                _ => return,
            };
            self.push("<!ENTITY ");
            if matches!(
                entity.etype,
                XML_INTERNAL_PARAMETER_ENTITY | XML_EXTERNAL_PARAMETER_ENTITY
            ) {
                self.push("% ");
            }
            self.chars(entity.name);
            if internal {
                self.push(" ");
                if entity.orig.is_null() {
                    self.entity_content(entity.content);
                } else {
                    self.quoted(entity.orig);
                }
            } else if entity.ExternalID.is_null() {
                self.push(" SYSTEM ");
                self.quoted(entity.SystemID);
            } else {
                self.ids(entity.ExternalID, entity.SystemID);
            }
            if entity.etype == XML_EXTERNAL_GENERAL_UNPARSED_ENTITY && !entity.content.is_null() {
                self.push(" NDATA ");
                self.chars(if entity.orig.is_null() {
                    entity.content
                } else {
                    entity.orig
                });
            }
            self.push(">\n");
        }
    }

    /// The value of an entity whose text is not known: a `%` in it would start a reference (`xmlDumpEntityContent`).
    unsafe fn entity_content(&mut self, content: *const XmlChar) {
        let mut part = Text::default();
        // SAFETY: see the type.
        unsafe { part.chars(content) };
        let text = part.finish();
        if text.contains('%') {
            let text = text.replace('"', "&quot;").replace('%', "&#x25;");
            self.push("\"");
            self.push(&text);
            self.push("\"");
        } else {
            write_quoted(&mut self.0, &text);
        }
    }
}
