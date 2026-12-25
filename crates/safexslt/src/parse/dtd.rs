//! What a DTD declares: entities, notations, elements and attributes.
//!
//! `super::parser` fills the model from the internal and the external subset. Entity references expand
//! [`EntityDecl::Internal`] values. Attribute defaults are kept in [`Dtd::defaults`] and inserted by the
//! parser when it reads a start tag (`xmlAddDefAttrs`); types other than CDATA are kept in
//! [`Dtd::special`], because their values are normalized while they are read (`xmlParseAttValueInternal`).

use std::collections::{BTreeMap, BTreeSet};

/// Everything the DTD declared, in document order where order matters.
#[derive(Debug, Clone, Default)]
pub struct Dtd {
    /// General and parameter entity declarations, keyed by name. FIRST
    /// declaration wins: `xmlAddEntity` refuses to redeclare a name already
    /// in the table (entities.c:269-279, XML_WAR_ENTITY_REDEFINED warning),
    /// and lookups (`xmlGetDocEntity`/`xmlGetParameterEntity`,
    /// entities.c:208/428) consult the internal subset before the external
    /// one — use [`Dtd::declare_entity`], which mirrors this.
    pub entities: BTreeMap<String, EntityDecl>,
    /// The names whose declaration landed in the EXTERNAL subset's table
    /// (`xmlSAX2EntityDecl` with `inSubset == 2` → `extSubset->entities`,
    /// 2.11.9 entities.c:215-260). 2.11.9's `xmlGetDocEntity`
    /// (entities.c:541-563) searches the internal table FIRST and consults
    /// the external one ONLY when `doc->standalone != 1` — the merged
    /// first-wins map keeps the distinction for lookups: a name first
    /// declared internally is never gated (probed: the internal declaration
    /// wins even under standalone="yes"), an external-subset-only name is
    /// invisible under standalone="yes". Copied onto `tree::Document` at
    /// parse end, where `unparsed-entity-uri()` consults it.
    pub ext_entity_names: BTreeSet<String>,
    /// The EXTERNAL subset's OWN table (`extSubset->entities`),
    /// every general declaration that landed in it, first-wins WITHIN that table
    /// (2.11.9 `xmlAddDtdEntity` → `xmlAddEntity(dtd, ...)`, entities.c:336-354,
    /// and `xmlHashAddEntry` refuses a duplicate, entities.c:277-283). The two
    /// subsets have SEPARATE tables, so a name declared internally AND externally
    /// sits in both — the internal declaration does NOT block the external one.
    /// [`Dtd::entities`] keeps only the winner, so this is the only place the
    /// shadowed declaration survives; [`crate::xinclude::Ctxt::merge_entities`]
    /// scans it as libxml2's second hash scan (:1230-1245). Parameter entities
    /// live in `pentities` and are never recorded here (entities.c:261-266).
    pub ext_entities: BTreeMap<String, EntityDecl>,
    /// NOTATION declarations: name → system literal (empty when PUBLIC-only).
    pub notations: BTreeMap<String, String>,
    /// ATTLIST declarations in declaration order. The same element may be
    /// declared several times; consumers must apply them in order (libxml2's
    /// `attsDefault`/`attsSpecial` lists behave this way).
    pub attlists: Vec<AttlistDecl>,
    /// Defaults registerable for start-tag insertion (`xmlAddDefAttrs`,
    /// parser.c:1054, called from parser.c:6093): `(element raw name,
    /// attribute raw name, value)`, in declaration order. Only the FIRST
    /// declaration of an (element, attribute) pair contributes — a later
    /// declaration finds the pair already in `attsSpecial` and returns before
    /// registering (parser.c:1069-1072). Values are space-normalized for
    /// non-CDATA types (parser.c:6068) and entity/char-reference expanded.
    pub defaults: Vec<(String, String, String)>,
    /// `attsSpecial` (`xmlAddSpecialAttr`, parser.c:1185, called from
    /// parser.c:6096): the FIRST declared type per (element raw name,
    /// attribute raw name); a redeclaration cannot replace it (`xmlHashAdd2`
    /// refuses existing keys, parser.c:1199). CDATA entries are dropped once
    /// the DTD is complete (`xmlCleanSpecialAttr`, parser.c:1230/10493), so
    /// [`Dtd::special_type`] hides them from start-tag lookups.
    pub special: BTreeMap<(String, String), AttrType>,
    /// `dtd->attributes` (valid.c:1568 `xmlAddAttributeDecl`, reached through
    /// SAX2.c:639 `xmlSAX2AttributeDecl` while the internal subset is parsed):
    /// every AttDef recorded under the SPLIT QName key (element raw name,
    /// local name, prefix) — `xmlSplitQName4` semantics: first ':', malformed
    /// names (`:x`, `x:`) stay whole with no prefix. First declaration of a
    /// key wins (`xmlHashAdd3` refuses duplicates, valid.c:1682). This is the
    /// table `xmlIsID`/`xmlIsRef` consult for ID/IDREF registration
    /// (SAX2.c:2113-2120) — distinct from [`Dtd::special`]'s raw-name keys,
    /// and the two disagree for attributes whose prefix is undefined in the
    /// document. CDATA declarations stay in it (`xmlCleanSpecialAttr` only
    /// cleans `attsSpecial`), so callers check the type themselves.
    pub attr_decls: BTreeMap<(String, String, Option<String>), AttrType>,
    /// The same table's DEFAULT VALUES, keyed identically
    /// (element raw name, attribute local name, attribute prefix). `Some(v)`
    /// when the AttDef carried a literal (`#FIXED` or `="..."`, i.e.
    /// `attrDecl->defaultValue != NULL`), `None` for `#IMPLIED`/`#REQUIRED`.
    /// Same first-wins rule and same internal-before-external merge as
    /// [`Dtd::attr_decls`] (`xmlHashAddEntry3` refuses a duplicate key,
    /// valid.c:2102; an external AttDef is refused outright when the internal
    /// subset already declared the key, valid.c:2035-2043 — which the merged
    /// first-wins map reproduces because internal declarations are recorded
    /// first). Consulted by `xmlHasProp`'s DTD branch through
    /// [`crate::tree::Document::dtd_attr_default`].
    pub attr_defaults: BTreeMap<(String, String, Option<String>), Option<String>>,
    /// The parameter entities, which have names of their own: `%a;` and `&a;` may both exist
    /// (`dtd->pentities`, entities.c:261-266).
    pub parameters: BTreeMap<String, EntityDecl>,
    /// Whether the DOCTYPE carried a PUBLIC/SYSTEM external identifier
    /// (`ctxt->hasExternalSubset`, set in xmlParseDocTypeDecl BEFORE the
    /// subset is loaded — 2.11.9 parser.c:8303, so a MISSING SYSTEM file
    /// still counts). Used by the undeclared-entity rule for BOTH PEs
    /// (2.11.9 parser.c:7946) and general references (:7596-7611; there is no
    /// `xmlHandleUndeclaredEntity` helper in 2.11.9).
    pub has_external_subset: bool,
    /// Whether a parameter-entity reference COMPLETED (`ctxt->hasPErefs`).
    /// 2.11.9 sets it at the END of xmlParsePEReference (parser.c:8052),
    /// AFTER the undeclared check (:7946) — so the FIRST undeclared `%pe;`
    /// in a document with no external subset sees 0 and is fatal.
    pub has_perefs: bool,
}

impl Dtd {
    /// Register an entity declaration with libxml2's first-wins semantics
    /// (`xmlAddEntity`, entities.c:186): a name already in the table keeps
    /// its first declaration (the redeclaration only raises the non-fatal
    /// XML_WAR_ENTITY_REDEFINED warning, entities.c:269-279). The MERGED lookup
    /// [`Dtd::entities`] behaves that way across both subsets — internal
    /// declarations are parsed first (parser.c:10781-10797) and therefore win.
    /// `external` records
    /// which subset the declaration came from (`inSubset == 2` → the
    /// external table, gated by standalone in `xmlGetDocEntity`); only a
    /// FIRST (newly inserted) external declaration is recorded. The external subset's OWN table
    /// ([`Dtd::ext_entities`]) is filled
    /// independently — an internal declaration does not block it, because
    /// libxml2 hashes into two different tables (SAX2.c:640-661).
    ///
    /// The merge itself is [`merge_entity`], shared with the capi copy-IN road
    /// (`tree::Document::declare_entity`) so the two can never drift.
    pub fn declare_entity(&mut self, name: String, decl: EntityDecl, external: bool) {
        if is_parameter(&decl) {
            self.parameters.entry(name).or_insert(decl);
            return;
        }
        merge_entity(
            &mut self.entities,
            &mut self.ext_entity_names,
            &mut self.ext_entities,
            name,
            decl,
            external,
        );
    }

    /// The `attsSpecial` lookup a start tag performs per attribute
    /// (`xmlHashQLookup2`, parser.c:8590): an exact QName match — the
    /// document's element/attribute `(prefix, local)` pair must reconstruct
    /// the raw DTD name (`xmlStrQEqual`, xmlstring.c:181). CDATA declarations
    /// are invisible: they are cleaned from the table before the document
    /// element is parsed (parser.c:10493), and a non-validating parser treats
    /// every attribute with no declaration as CDATA.
    pub fn special_type(&self, elem_raw: &str, attr_raw: &str) -> Option<&AttrType> {
        self.special
            .get(&(elem_raw.to_string(), attr_raw.to_string()))
            .filter(|t| !matches!(t, AttrType::CData))
    }

    /// The `xmlGetDtdQAttrDesc` lookup (valid.c:2954) that `xmlIsID` and
    /// `xmlIsRef` perform for ID/IDREF registration: an exact (element,
    /// name, prefix) match against the split-QName declaration table. Note
    /// the two callers disagree on the element key — `xmlIsID` passes the
    /// element's full QName (valid.c:2360), `xmlIsRef` its stored name
    /// (valid.c:2677); the parser reproduces that discrepancy as-is.
    pub fn qattr_type(&self, elem: &str, name: &str, prefix: Option<&str>) -> Option<&AttrType> {
        self.attr_decls.get(&(
            elem.to_string(),
            name.to_string(),
            prefix.map(str::to_string),
        ))
    }
}

/// The entity merge BOTH declaration roads run: [`Dtd::declare_entity`]
/// on the CLI parse road and [`crate::tree::Document::declare_entity`] on the
/// capi copy-IN road. Internal declarations are merged FIRST (they win), then
/// the external ones; `external` marks a declaration that came from the
/// external subset. First-wins within each table mirrors libxml2's hash
/// (`xmlHashAddEntry` refuses a duplicate, entities.c:277-283); the external
/// subset's OWN table keeps its own first-wins copy (an internal declaration
/// does not block it — libxml2 hashes into two tables, SAX2.c:640-661); and an
/// external-only name lands in [`ext_entity_names`], which
/// [`crate::tree::Document::entity_uri`] gates on standalone
/// (xmlGetDocEntity, entities.c:541-563).
pub(crate) fn merge_entity(
    entities: &mut BTreeMap<String, EntityDecl>,
    ext_entity_names: &mut BTreeSet<String>,
    ext_entities: &mut BTreeMap<String, EntityDecl>,
    name: String,
    decl: EntityDecl,
    external: bool,
) {
    if is_parameter(&decl) {
        return;
    }
    if external && !ext_entities.contains_key(&name) {
        ext_entities.insert(name.clone(), decl.clone());
    }
    if entities.contains_key(&name) {
        return;
    }
    entities.insert(name.clone(), decl);
    if external {
        ext_entity_names.insert(name);
    }
}

/// True for the two PARAMETER forms, which libxml2 hashes into `dtd->pentities`
/// instead of `dtd->entities` (2.11.9 entities.c:261-266). Neither the merge's
/// two scans nor [`Dtd::ext_entities`] ever sees them.
fn is_parameter(decl: &EntityDecl) -> bool {
    matches!(
        decl,
        EntityDecl::InternalParameter(_) | EntityDecl::ExternalParameter { .. }
    )
}

/// One `<!ENTITY ...>` declaration.
#[derive(Debug, Clone)]
pub enum EntityDecl {
    /// `<!ENTITY name "value">` — the value has character references expanded
    /// and general entity references left as raw `&name;` text
    /// (`xmlParseEntityValue` + `xmlExpandPEsInEntityValue`, parser.c:3647).
    InternalGeneral(String),
    /// `<!ENTITY % name "value">` — same value rules; spliced into the subset
    /// at `%name;` references.
    InternalParameter(String),
    /// `<!ENTITY name SYSTEM "uri">` (parsed) or with PUBLIC. `uri` is the
    /// system id RESOLVED against the URI of the file being parsed at
    /// declaration time (SAX2.c:565-599); `None` when the declaration carried
    /// only a PUBLIC id or the system id could not be resolved — references to
    /// such an entity expand to nothing (non-fatal). `system` is the RAW
    /// literal as written (`ent->SystemID`, which is what
    /// `xmlXIncludeMergeEntity` — xinclude-2.11.9.c:1155 — compares), while
    /// `uri` is the resolved `ent->URI` that a merge copies into the target.
    ExternalGeneralParsed {
        uri: Option<String>,
        system: Option<String>,
        public: Option<String>,
    },
    /// `<!ENTITY name SYSTEM "uri" NDATA notation>` — unparsed. `system` is
    /// the raw literal, `uri` the resolved one (see above).
    ExternalGeneralUnparsed {
        uri: Option<String>,
        system: Option<String>,
        public: Option<String>,
        notation: String,
    },
    /// `<!ENTITY % name SYSTEM "uri">`.
    ExternalParameter {
        uri: Option<String>,
        public: Option<String>,
    },
}

impl EntityDecl {
    /// True for the two literal (internal) forms whose value the parser can expand.
    pub fn is_internal(&self) -> bool {
        matches!(
            self,
            EntityDecl::InternalGeneral(_) | EntityDecl::InternalParameter(_)
        )
    }
}

/// One `<!ATTLIST name ...>` declaration.
#[derive(Debug, Clone)]
pub struct AttlistDecl {
    pub element: String,
    pub attrs: Vec<AttrDecl>,
}

/// One `AttDef` inside an ATTLIST.
#[derive(Debug, Clone)]
pub struct AttrDecl {
    pub name: String,
    pub atype: AttrType,
    pub default: AttrDefault,
}

/// `AttType` (parser.c:5959 `xmlParseAttributeType`). Note libxml2's quirk:
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrType {
    CData,
    Id,
    IdRef,
    IdRefs,
    Entity,
    Entities,
    Nmtoken,
    Nmtokens,
    Notation(Vec<String>),
    Enumerated(Vec<String>),
}

/// `DefaultDecl` (parser.c:5699 `xmlParseDefaultDecl`). Values are stored
/// already expanded (charrefs/entities) and, for non-CDATA types, space-
/// normalized (`xmlAttrNormalizeSpace`, parser.c:988).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrDefault {
    Implied,
    Required,
    Fixed(String),
    Default(String),
}

impl AttrDefault {
    /// The literal default value, if any (not #IMPLIED/#REQUIRED).
    pub fn value(&self) -> Option<&str> {
        match self {
            AttrDefault::Fixed(v) | AttrDefault::Default(v) => Some(v),
            AttrDefault::Implied | AttrDefault::Required => None,
        }
    }
}

/// `xmlAttrNormalizeSpace` (parser.c:988): discard leading and trailing 0x20
/// and replace runs of 0x20 by a single space. Only 0x20 is collapsed — tabs
/// and newlines were already turned into spaces while parsing the value.
pub fn normalize_space(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while chars.peek() == Some(&' ') {
        chars.next();
    }
    while let Some(c) = chars.next() {
        if c == ' ' {
            while chars.peek() == Some(&' ') {
                chars.next();
            }
            if chars.peek().is_some() {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_space_matches_libxml2() {
        assert_eq!(normalize_space("  a  b  "), "a b");
        assert_eq!(normalize_space("a b"), "a b");
        assert_eq!(normalize_space("   "), "");
        assert_eq!(normalize_space(""), "");
        assert_eq!(normalize_space(" a b "), "a b");
        // Only 0x20 is collapsed; tabs survive (they were converted to spaces
        // by the AttValue parser before this runs).
        assert_eq!(normalize_space("a\tb"), "a\tb");
    }

    #[test]
    fn default_value_extraction() {
        assert_eq!(AttrDefault::Default("x".into()).value(), Some("x"));
        assert_eq!(AttrDefault::Fixed("x".into()).value(), Some("x"));
        assert_eq!(AttrDefault::Implied.value(), None);
        assert_eq!(AttrDefault::Required.value(), None);
    }

    #[test]
    fn entity_internal_check() {
        assert!(EntityDecl::InternalGeneral("x".into()).is_internal());
        assert!(EntityDecl::InternalParameter("x".into()).is_internal());
        assert!(
            !EntityDecl::ExternalGeneralParsed {
                uri: Some("x".into()),
                system: None,
                public: None
            }
            .is_internal()
        );
    }

    #[test]
    fn the_external_table_keeps_a_shadowed_declaration() {
        let mut dtd = Dtd::default();
        dtd.declare_entity("e".into(), EntityDecl::InternalGeneral("v".into()), false);
        dtd.declare_entity(
            "e".into(),
            EntityDecl::ExternalGeneralUnparsed {
                uri: Some("u".into()),
                system: Some("s".into()),
                public: None,
                notation: "png".into(),
            },
            true,
        );
        // The MERGED lookup keeps the internal winner, so the name is not gated
        // by standalone (`xmlGetDocEntity` finds it in the internal table first).
        assert!(matches!(&dtd.entities["e"], EntityDecl::InternalGeneral(v) if v == "v"));
        assert!(dtd.ext_entity_names.is_empty());
        // The external subset's OWN table holds the shadowed declaration — the
        // entity merge's second scan (:1230-1245) reads it.
        assert!(matches!(
            &dtd.ext_entities["e"],
            EntityDecl::ExternalGeneralUnparsed { system, .. } if system.as_deref() == Some("s")
        ));
        // first-wins WITHIN the external table
        dtd.declare_entity(
            "e".into(),
            EntityDecl::ExternalGeneralUnparsed {
                uri: None,
                system: Some("t".into()),
                public: None,
                notation: "png".into(),
            },
            true,
        );
        assert!(matches!(
            &dtd.ext_entities["e"],
            EntityDecl::ExternalGeneralUnparsed { system, .. } if system.as_deref() == Some("s")
        ));
        // an external-only name lands in BOTH and stays standalone-gated
        dtd.declare_entity(
            "f".into(),
            EntityDecl::ExternalGeneralParsed {
                uri: None,
                system: Some("s".into()),
                public: None,
            },
            true,
        );
        assert!(dtd.ext_entity_names.contains("f"));
        assert!(dtd.ext_entities.contains_key("f"));
        // parameter declarations hash into `pentities`, never into this table
        dtd.declare_entity(
            "pe".into(),
            EntityDecl::ExternalParameter {
                uri: None,
                public: None,
            },
            true,
        );
        assert!(!dtd.ext_entities.contains_key("pe"));
        assert!(matches!(
            &dtd.parameters["pe"],
            EntityDecl::ExternalParameter { .. }
        ));
    }

    #[test]
    fn special_type_lookup() {
        let mut dtd = Dtd::default();
        dtd.special
            .insert(("a".to_string(), "x".to_string()), AttrType::Id);
        dtd.special
            .insert(("a".to_string(), "c".to_string()), AttrType::CData);
        // exact QName match against the raw DTD names
        assert_eq!(dtd.special_type("a", "x"), Some(&AttrType::Id));
        // CDATA is cleaned from the table before the document is parsed
        assert_eq!(dtd.special_type("a", "c"), None);
        assert_eq!(dtd.special_type("a", "y"), None);
        assert_eq!(dtd.special_type("b", "x"), None);
        // a prefixed document attribute must reconstruct the raw DTD name
        assert_eq!(dtd.special_type("a", "x"), Some(&AttrType::Id));
    }

    #[test]
    fn qattr_type_split_key_lookup() {
        let mut dtd = Dtd::default();
        // `<!ATTLIST a p:x ID>` splits to (local "x", prefix "p", elem "a").
        dtd.attr_decls.insert(
            ("a".to_string(), "x".to_string(), Some("p".to_string())),
            AttrType::Id,
        );
        // `<!ATTLIST a y IDREF>` has no prefix.
        dtd.attr_decls
            .insert(("a".to_string(), "y".to_string(), None), AttrType::IdRef);
        assert_eq!(dtd.qattr_type("a", "x", Some("p")), Some(&AttrType::Id));
        assert_eq!(dtd.qattr_type("a", "y", None), Some(&AttrType::IdRef));
        // The prefix must match: (local, no-prefix) != (local, "p").
        assert_eq!(dtd.qattr_type("a", "x", None), None);
        assert_eq!(dtd.qattr_type("a", "y", Some("p")), None);
        // The element name is the raw ATTLIST string.
        assert_eq!(dtd.qattr_type("b", "x", Some("p")), None);
        assert_eq!(dtd.qattr_type("a", "z", None), None);
    }
}
