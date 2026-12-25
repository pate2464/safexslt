//! Tests: doctype.

use super::*;

#[test]
fn namespaces_empty_default_declares_no_binding() {
    // SAX2.c:1545-1547 — xmlSetNs fires only when the href is NON-empty
    // or the prefix is non-NULL: xmlns="" does NOT bind — the element
    // stays in no namespace (the "undeclare" semantics), so an unprefixed
    // name test / pattern matches it (xpath.c:10182 `cur->ns == NULL`).
    // The declaration itself is still kept (probe 26 above); an empty
    // PREFIXED declaration never reaches this point (fatal, :9402).
    let doc = ok("<a xmlns=\"\"><b/><c xmlns=\"urn:d\"/></a>");
    let a = root_element(&doc);
    assert_eq!(doc.get(a).ns, None);
    let kids = doc.children(a);
    // b inherits the empty default → unbound
    assert_eq!(doc.get(kids[0]).ns, None);
    assert_eq!(doc.namespace_uri(kids[0]), None);
    // c declares a non-empty default → bound
    assert_eq!(doc.namespace_uri(kids[1]), Some("urn:d"));
    // the undeclare round-trip: xsl:copy of f (unbound via xmlns="")
    // under a bound parent adds xmlns="" — runtime.rs test
    // copy_undeclared_default_ns_stays_undeclared.
}

#[test]
fn colon_in_dtd_names() {
    // NS_ERR_COLON for entity/notation names (parser.c:5415/5319 —
    // ERROR): TOLERATED, libxml2 logs to stderr but continues parsing.
    let doc = ok("<!DOCTYPE a [<!ENTITY a:b \"x\">]><a/>");
    // Entity declarations are in DTD, not document tree
    assert_eq!(doc.children(root_element(&doc)).len(), 0);

    let doc = ok("<!DOCTYPE a [<!ENTITY % a:b \"x\">]><a/>");
    assert_eq!(doc.children(root_element(&doc)).len(), 0);

    let doc = ok("<!DOCTYPE a [<!NOTATION a:b SYSTEM \"n.not\">]><a/>");
    assert_eq!(doc.children(root_element(&doc)).len(), 0);

    // the colon check precedes SPACE_REQUIRED (:5420/:5324)
    // Tolerated: libxml2 logs to stderr but continues parsing
    err("<!DOCTYPE a [<!ENTITY a:b\"x\">]><a/>");

    // a notation URI is NOT xmlParseURI-checked
    ok("<!DOCTYPE a [<!NOTATION n SYSTEM \"a b\">]><a/>");
}

#[test]
fn doctype_handling() {
    ok("<!DOCTYPE a><a/>");
    ok("<!DOCTYPE a SYSTEM \"a.dtd\"><a/>");
    ok("<!DOCTYPE a [\n<!ELEMENT a (#PCDATA)>\n]><a/>");
    ok("<!DOCTYPE a [\n<!ENTITY foo \"bar\">\n]><a/>");
    err("<!DOCTYPE><a/>"); // no name
    err("<!DOCTYPE a<a/>"); // neither '[' nor '>'
    // the subset's terminating `]` is the one not part of `]]`/`]>`;
    // `]]` inside a quoted default value must not end the subset early.
    ok("<!DOCTYPE a [ <!ATTLIST b c CDATA \"x]]y\"> ]><a/>");
    ok("<!DOCTYPE a [ <!NOTATION png SYSTEM \"x\"> ]><a/>");
    // Conditional sections are NOT allowed in the internal subset:
    // xmlParseInternalSubset only routes `<![` to xmlParseConditionalSections
    // under PARSER_EXTERNAL (parser.c:8058), so internally it hits the
    // markupdecl default case → fatal INT_SUBSET_NOT_FINISHED (parser.c:6966).
    err("<!DOCTYPE a [ <![IGNORE[ whatever ]]> ]><a/>");
}

#[test]
fn dtd_element_decls() {
    ok("<!DOCTYPE a [<!ELEMENT a EMPTY><!ELEMENT b ANY>]><a/>");
    ok("<!DOCTYPE a [<!ELEMENT c (d,e)><!ELEMENT d (e)?><!ELEMENT e (f)*>]><a/>");
    ok("<!DOCTYPE a [<!ELEMENT g (#PCDATA)*><!ELEMENT h (#PCDATA|i)*>]><a/>");
    ok("<!DOCTYPE a [<!ELEMENT i (#PCDATA)>]><a/>"); // '*' optional after ')'
    dtd_err("<!DOCTYPE a [<!ELEMENT j>k]><a/>"); // ELEMCONTENT_NOT_STARTED
    dtd_err("<!DOCTYPE a [<!ELEMENT k (l,m|n)>]><a/>"); // SEPARATOR_REQUIRED
    dtd_err("<!DOCTYPE a [<!ELEMENT l (m>]><a/>"); // ELEMCONTENT_NOT_FINISHED
    dtd_err("<!DOCTYPE a [<!ELEMENT m (#PCDATA|n)>]><a/>"); // MIXED_NOT_STARTED
    dtd_err("<!DOCTYPE a [<!ELEMENT n (#PCDATA|o?)*>]><a/>"); // occurrence on member
    dtd_err("<!DOCTYPE a [<!ELEMENT o EMPTY]><a/>"); // GT_REQUIRED
}

#[test]
fn dtd_content_depth_limit() {
    // libxml2 2.11.9 caps the group depth at 128 and, with XML_PARSE_HUGE, at 2048
    // (parser-2.11.9.c:6223-6229). The outer '(' is consumed by the ELEMENT parser, so n parens
    // recurse n deep. PROBED: 128 parens parse and 129 fail; under `--huge` 2048 parse and 2049
    // fail.
    let model = |n: usize| format!("{}x{}", "(".repeat(n), ")".repeat(n));
    let doc = |n: usize| format!("<!DOCTYPE a [<!ELEMENT b {}>]><a/>", model(n));
    ok(&doc(128));
    dtd_err(&doc(129));
    let huge = ParseOptions {
        huge: true,
        ..XSLT_PARSE_OPTIONS
    };
    let deep_ok = doc(2048);
    let deep_err = doc(2049);
    on_deep_stack(move || {
        assert!(parse_at(deep_ok.as_bytes(), None, huge).is_ok());
        assert!(parse_at(deep_err.as_bytes(), None, huge).is_err());
    });
}

#[test]
fn dtd_attlist_types_and_defaults() {
    let (_, dtd) = parse_dtd(
        "<!DOCTYPE a [<!ATTLIST a b CDATA \"x\" c ID \"i\" d IDREF #IMPLIED \
                            e IDREFS \"a b\" f ENTITY \"g\" h NMTOKEN \"t\" i NMTOKENS \"t u\" \
                            j NOTATION (k|l) \"m\" o (p|q) \"r\">]><a/>",
    );
    let decl = &dtd.attlists[0];
    assert_eq!(decl.element, "a");
    assert_eq!(decl.attrs.len(), 9);
    assert_eq!(decl.attrs[0].atype, AttrType::CData);
    assert_eq!(decl.attrs[0].default, AttrDefault::Default("x".into()));
    assert_eq!(decl.attrs[1].atype, AttrType::Id);
    assert_eq!(decl.attrs[2].default, AttrDefault::Implied);
    assert_eq!(decl.attrs[2].default.value(), None);
    assert_eq!(decl.attrs[3].atype, AttrType::IdRefs);
    assert_eq!(decl.attrs[4].atype, AttrType::Entity);
    assert_eq!(decl.attrs[5].atype, AttrType::Nmtoken);
    assert_eq!(decl.attrs[6].atype, AttrType::Nmtokens);
    assert_eq!(
        decl.attrs[7].atype,
        AttrType::Notation(vec!["k".into(), "l".into()])
    );
    assert_eq!(decl.attrs[7].default.value(), Some("m"));
    assert_eq!(
        decl.attrs[8].atype,
        AttrType::Enumerated(vec!["p".into(), "q".into()])
    );
    assert_eq!(decl.attrs[8].default.value(), Some("r"));

    let (_, dtd) = parse_dtd("<!DOCTYPE a [<!ATTLIST a b CDATA #FIXED \"v\">]><a/>");
    assert_eq!(
        dtd.attlists[0].attrs[0].default,
        AttrDefault::Fixed("v".into())
    );
    let (_, dtd) = parse_dtd("<!DOCTYPE a [<!ATTLIST a b CDATA #REQUIRED>]><a/>");
    assert_eq!(dtd.attlists[0].attrs[0].default, AttrDefault::Required);

    // parser.c:6068: non-CDATA defaults are space-normalized; CDATA is not.
    let (_, dtd) = parse_dtd(
        "<!DOCTYPE a [<!ATTLIST a b NMTOKEN \"  x   y  \" \
                            c CDATA \"  x   y  \">]><a/>",
    );
    assert_eq!(dtd.attlists[0].attrs[0].default.value(), Some("x y"));
    assert_eq!(dtd.attlists[0].attrs[1].default.value(), Some("  x   y  "));
}

#[test]
fn attlist_defaults_reach_the_document() {
    // `xmlHasProp`'s DTD branch (tree.c:6794-6812) reads
    // `attrDecl->defaultValue` off `doc->intSubset->attributes`, keyed
    // (element RAW name, attribute local, attribute prefix), FIRST wins.
    let key =
        |e: &str, a: &str, p: Option<&str>| (e.to_string(), a.to_string(), p.map(str::to_string));
    let (doc, dtd) = parse_dtd(
        "<!DOCTYPE doc [<!ATTLIST include href CDATA \"res.xml\" parse CDATA \"text\">\
                            <!ATTLIST xi:include href CDATA \"other.xml\">\
                            <!ATTLIST doc note CDATA #IMPLIED>]><doc/>",
    );
    assert_eq!(
        dtd.attr_defaults.get(&key("include", "href", None)),
        Some(&Some("res.xml".to_string()))
    );
    assert_eq!(
        dtd.attr_defaults.get(&key("include", "parse", None)),
        Some(&Some("text".to_string()))
    );
    // The RAW element name is the key, so "xi:include" is a DIFFERENT key
    // that xmlHasProp — which passes node->name, the LOCAL name — never
    // reaches. That ATTLIST only works through the DTDATTR property insert.
    assert_eq!(
        dtd.attr_defaults.get(&key("xi:include", "href", None)),
        Some(&Some("other.xml".to_string()))
    );
    // #IMPLIED records the key with NO value (defaultValue == NULL).
    assert_eq!(
        dtd.attr_defaults.get(&key("doc", "note", None)),
        Some(&None)
    );
    // The table is copied onto the Document, where xmlHasProp reaches it.
    assert!(doc.has_int_subset);
    assert_eq!(
        doc.attr_defaults.get(&key("include", "href", None)),
        Some(&Some("res.xml".to_string()))
    );
    // FIRST declaration wins: xmlHashAddEntry3 refuses the duplicate
    // (valid.c:2102), so a later value cannot fill an #IMPLIED hole.
    let (_, dtd) = parse_dtd(
        "<!DOCTYPE doc [<!ATTLIST include href CDATA #IMPLIED>\
                            <!ATTLIST include href CDATA \"res.xml\">]><doc/>",
    );
    assert_eq!(
        dtd.attr_defaults.get(&key("include", "href", None)),
        Some(&None)
    );
    // A prefixed attribute name splits, exactly as xmlGetDtdAttrDesc does.
    let (_, dtd) = parse_dtd("<!DOCTYPE doc [<!ATTLIST include xi:href CDATA \"r\">]><doc/>");
    assert_eq!(
        dtd.attr_defaults.get(&key("include", "href", Some("xi"))),
        Some(&Some("r".to_string()))
    );
    assert_eq!(dtd.attr_defaults.get(&key("include", "href", None)), None);
    // No DOCTYPE at all: nothing recorded, and the Document stays gated.
    let (doc, dtd) = parse_dtd("<doc/>");
    assert!(dtd.attr_defaults.is_empty());
    assert!(doc.attr_defaults.is_empty());
    assert!(!doc.has_int_subset);
}

#[test]
fn default_value_validators_match_the_productions() {
    // Ports of valid.c:3603/3651/3721/3774.
    // Name (ID/IDREF/ENTITY/NOTATION):
    assert!(validate_name_value("abc"));
    assert!(validate_name_value("a:b")); // ':' is a NameStartChar
    assert!(validate_name_value("_a-1.b"));
    assert!(validate_name_value("é")); // 0xE9 is in 0xD8..=0xF6
    assert!(!validate_name_value(""));
    assert!(!validate_name_value("1abc"));
    assert!(!validate_name_value("-abc"));
    assert!(!validate_name_value("a b"));
    assert!(!validate_name_value("a\tb"));
    // Names (IDREFS): 0x20-separated ONLY (erratum E20); a trailing
    // run of 0x20 fails — val 0 hits the NameStart test.
    assert!(validate_names_value("a b"));
    assert!(validate_names_value("a  b")); // the inner skip runs spaces
    assert!(validate_names_value("a"));
    assert!(!validate_names_value(""));
    assert!(!validate_names_value(" a"));
    assert!(!validate_names_value("a "));
    assert!(!validate_names_value("a\tb"));
    assert!(!validate_names_value("1a"));
    // Nmtoken: the FIRST char may be a NameChar.
    assert!(validate_nmtoken_value("a"));
    assert!(validate_nmtoken_value("-a.1"));
    assert!(validate_nmtoken_value("1"));
    assert!(!validate_nmtoken_value(""));
    assert!(!validate_nmtoken_value("a b"));
    // Nmtokens (NMTOKENS/ENUMERATION): leading IS_BLANK is skipped and
    // a trailing run of 0x20 ends the value with 1 (valid.c:3802).
    assert!(validate_nmtokens_value("a b"));
    assert!(validate_nmtokens_value("\ta"));
    assert!(validate_nmtokens_value("a "));
    assert!(validate_nmtokens_value(" a b "));
    assert!(!validate_nmtokens_value(""));
    assert!(!validate_nmtokens_value("a\tb"));
    assert!(!validate_nmtokens_value("a b\t"));
    // The dispatch: CDATA is never checked.
    assert!(attr_default_valid(&AttrType::CData, "a b.xml"));
    assert!(!attr_default_valid(&AttrType::Id, "a b"));
    assert!(attr_default_valid(&AttrType::IdRefs, "a b"));
    assert!(!attr_default_valid(&AttrType::Nmtoken, "a b"));
    assert!(attr_default_valid(&AttrType::Nmtokens, "a b"));
}

#[test]
fn attlist_default_validation_nulls_invalid_values() {
    // xmlAddAttributeDecl (valid.c:2020-2028) NULLs a literal default whose production fails, so
    // xmlHasProp's DTD branch answers nothing.
    let key = |e: &str, a: &str| (e.to_string(), a.to_string(), None);
    // ID "a b.xml" — a space is not a Name char.
    let (_, dtd) = parse_dtd("<!DOCTYPE doc [<!ATTLIST include href ID \"a b.xml\">]><doc/>");
    assert_eq!(dtd.attr_defaults.get(&key("include", "href")), Some(&None));
    // The attsDefault road is NOT gated: xmlAddDefAttrs (parser.c:6047-6051)
    // still receives the original value — the NULLing is LOCAL to
    // xmlAddAttributeDecl's parameter.
    assert_eq!(
        dtd.defaults,
        vec![(
            "include".to_string(),
            "href".to_string(),
            "a b.xml".to_string()
        )]
    );
    // A valid Name default stays.
    let (_, dtd) = parse_dtd("<!DOCTYPE doc [<!ATTLIST include href ID \"ab.xml\">]><doc/>");
    assert_eq!(
        dtd.attr_defaults.get(&key("include", "href")),
        Some(&Some("ab.xml".to_string()))
    );
    // NMTOKEN "a b.xml" — the same NULLing; a NameChar-led
    // value stays.
    let (_, dtd) = parse_dtd("<!DOCTYPE doc [<!ATTLIST include href NMTOKEN \"a b.xml\">]><doc/>");
    assert_eq!(dtd.attr_defaults.get(&key("include", "href")), Some(&None));
    let (_, dtd) = parse_dtd("<!DOCTYPE doc [<!ATTLIST include href NMTOKEN \"-a.b\">]><doc/>");
    assert_eq!(
        dtd.attr_defaults.get(&key("include", "href")),
        Some(&Some("-a.b".to_string()))
    );
    // IDREFS with a tab: Names are 0x20-separated only (charref 9).
    let (_, dtd) = parse_dtd("<!DOCTYPE doc [<!ATTLIST doc note IDREFS \"x&#9;y\">]><doc/>");
    assert_eq!(dtd.attr_defaults.get(&key("doc", "note")), Some(&None));
    let (_, dtd) = parse_dtd("<!DOCTYPE doc [<!ATTLIST doc note IDREFS \"x y\">]><doc/>");
    assert_eq!(
        dtd.attr_defaults.get(&key("doc", "note")),
        Some(&Some("x y".to_string()))
    );
    // ENUMERATION runs the Nmtokens production, NOTATION the Name one.
    let (_, dtd) = parse_dtd("<!DOCTYPE doc [<!ATTLIST doc note (x|y) \"x&#9;y\">]><doc/>");
    assert_eq!(dtd.attr_defaults.get(&key("doc", "note")), Some(&None));
    let (_, dtd) = parse_dtd("<!DOCTYPE doc [<!ATTLIST doc note NOTATION (k|l) \"k l\">]><doc/>");
    assert_eq!(dtd.attr_defaults.get(&key("doc", "note")), Some(&None));
    // #FIXED is validated like a plain literal default.
    let (_, dtd) = parse_dtd("<!DOCTYPE doc [<!ATTLIST doc note ID #FIXED \"a b\">]><doc/>");
    assert_eq!(dtd.attr_defaults.get(&key("doc", "note")), Some(&None));
    // CDATA is never checked — the existing DTD-default cases keep working.
    let (_, dtd) = parse_dtd("<!DOCTYPE doc [<!ATTLIST doc note CDATA \"a b.xml\">]><doc/>");
    assert_eq!(
        dtd.attr_defaults.get(&key("doc", "note")),
        Some(&Some("a b.xml".to_string()))
    );
}

#[test]
fn dtdattr_default_inserted() {
    // general/bug-53: `defatt` exists only as an ATTLIST default.
    let doc = ok("<!DOCTYPE a [<!ATTLIST a defatt CDATA \"SUCCESS\">]><a/>");
    let a = root_element(&doc);
    assert_eq!(doc.attributes(a).len(), 1);
    let at = doc.attributes(a)[0];
    assert_eq!(doc.get(at).name, "defatt");
    assert_eq!(doc.get(at).value.as_deref(), Some("SUCCESS"));
}

#[test]
fn dtdattr_order_and_explicit_wins() {
    // Explicit attributes first (document order), then defaults in
    // declaration order; an explicit attribute suppresses its default
    // (parser.c:9260-9262).
    let doc = ok(
        "<!DOCTYPE a [<!ATTLIST a x CDATA \"1\"><!ATTLIST a y CDATA \"2\">\
                           <!ATTLIST a z CDATA \"3\">]><a z=\"e\" w=\"f\"/>",
    );
    let a = root_element(&doc);
    let names: Vec<&str> = doc
        .attributes(a)
        .iter()
        .map(|&i| doc.get(i).name.as_str())
        .collect();
    assert_eq!(names, vec!["z", "w", "x", "y"]);
    assert_eq!(doc.get(doc.attributes(a)[0]).value.as_deref(), Some("e"));
}

#[test]
fn dtdattr_first_declaration_wins() {
    // The attsSpecial guard (parser.c:1069-1072): only the FIRST
    // declaration of an (element, attribute) pair can register a default,
    // even if that first declaration has no default value itself.
    let doc = ok("<!DOCTYPE a [<!ATTLIST a x CDATA #IMPLIED><!ATTLIST a x CDATA \"2\">]><a/>");
    assert!(doc.attributes(root_element(&doc)).is_empty());
    let doc = ok("<!DOCTYPE a [<!ATTLIST a x CDATA \"1\"><!ATTLIST a x CDATA \"2\">]><a/>");
    let a = root_element(&doc);
    assert_eq!(doc.attributes(a).len(), 1);
    assert_eq!(doc.get(doc.attributes(a)[0]).value.as_deref(), Some("1"));
}

#[test]
fn dtdattr_namespace_defaults() {
    // Default xmlns declarations are pushed as real declarations
    // (parser.c:9068-9078) and visible to the element's own attributes.
    let doc = ok("<!DOCTYPE a [<!ATTLIST a xmlns:b CDATA \"urn:b\">]><a><c b:d=\"1\"/></a>");
    let a = root_element(&doc);
    assert_eq!(doc.resolve_namespace(a, "b"), Some("urn:b"));
    let c = doc.children(a)[0];
    let d = doc.attributes(c)[0];
    assert_eq!(doc.get(d).name, "d");
    assert_eq!(doc.namespace_uri(d), Some("urn:b"));

    // An explicit declaration on the element wins (parser.c:1726/1751).
    let doc = ok("<!DOCTYPE a [<!ATTLIST a xmlns CDATA \"urn:d\">]><a xmlns=\"urn:e\"/>");
    let a = root_element(&doc);
    assert_eq!(doc.namespace_declarations(a).len(), 1);
    assert_eq!(doc.resolve_namespace(a, ""), Some("urn:e"));

    // A declaration inherited from an ancestor is re-bound, not blocked.
    let doc = ok("<!DOCTYPE a [<!ATTLIST a xmlns CDATA \"urn:d\">]><b xmlns=\"urn:x\"><a/></b>");
    let b = doc.children(doc.root())[0];
    let a = doc.children(b)[0];
    assert_eq!(doc.resolve_namespace(a, ""), Some("urn:d"));
    assert_eq!(doc.resolve_namespace(b, ""), Some("urn:x"));
}

/// A DTD namespace default lands on the parser's in-scope stack too
/// (parser.c:9527-9550 pushes DTD namespace defaults), so the element's
/// CHILDREN resolve through it while it parses — and it leaves the scope
/// when the element closes, so a following sibling's prefixed attribute is
/// undefined again.
#[test]
fn dtd_namespace_default_is_in_scope_for_descendants_only() {
    let doc = ok(
        "<!DOCTYPE w [<!ATTLIST r xmlns:t CDATA \"urn:t\">]><w><r><s t:q=\"1\"/></r><u t:q=\"2\"/></w>",
    );
    let w = root_element(&doc);
    let r = doc.children(w)[0];
    let s = doc.children(r)[0];
    let q = doc.attributes(s)[0];
    assert_eq!(doc.get(q).name, "q");
    assert_eq!(doc.namespace_uri(q), Some("urn:t"));
    // u follows r — r's declaration popped at r's end tag (parser.c:9730),
    // so u's t:q is undefined: full QName, no binding.
    let u = doc.children(w)[1];
    let q2 = doc.attributes(u)[0];
    assert_eq!(doc.get(q2).name, "t:q");
    assert_eq!(doc.namespace_uri(q2), None);
}

#[test]
fn dtdattr_xml_prefix_default_vanishes() {
    // The `xml` prefix is never pushed (parser.c:1709).
    let doc = ok("<!DOCTYPE a [<!ATTLIST a xmlns:xml CDATA \"urn:x\">]><a/>");
    assert!(doc.namespace_declarations(root_element(&doc)).is_empty());
    // `xmlns:xmlns` has no such check on the default path — pushed.
    let doc = ok("<!DOCTYPE a [<!ATTLIST a xmlns:xmlns CDATA \"urn:n\">]><a/>");
    assert_eq!(
        doc.resolve_namespace(root_element(&doc), "xmlns"),
        Some("urn:n")
    );
}

#[test]
fn dtdattr_prefixed_element_name() {
    // DTD names are split with xmlSplitQName3 (parser.c:1084): "p:a"
    // applies only to <p:a>, never to <a>.
    let doc = ok("<!DOCTYPE a [<!ATTLIST p:a x CDATA \"1\">]><p:a xmlns:p=\"urn:p\"/>");
    assert_eq!(doc.attributes(root_element(&doc)).len(), 1);
    let doc = ok("<!DOCTYPE a [<!ATTLIST p:a x CDATA \"1\">]><a/>");
    assert!(doc.attributes(root_element(&doc)).is_empty());
}

#[test]
fn dtdattr_applies_at_any_depth() {
    let doc = ok("<!DOCTYPE a [<!ATTLIST b x CDATA \"1\">]><a><b/></a>");
    let a = root_element(&doc);
    assert!(doc.attributes(a).is_empty());
    let b = doc.children(a)[0];
    assert_eq!(doc.attributes(b).len(), 1);
    assert_eq!(doc.get(doc.attributes(b)[0]).value.as_deref(), Some("1"));
}

#[test]
fn dtdattr_xml_prefix_attribute() {
    // aprefix == "xml" binds to the reserved namespace (parser.c:9229-9232).
    let doc = ok("<!DOCTYPE a [<!ATTLIST a xml:d CDATA \"1\">]><a/>");
    let at = doc.attributes(root_element(&doc))[0];
    assert_eq!(doc.get(at).name, "d");
    assert_eq!(doc.namespace_uri(at), Some(XML_NS_URI));
}

#[test]
fn dtdattr_undefined_prefix_explicit_suppresses_default() {
    // 2.11.9 suppresses a plain default when an explicit attribute with
    // the same (local, prefix) is present — whether or not the prefix is
    // defined (parser.c:9556-9560; probe 110: the oracle keeps only the
    // explicit one). 2.16's attrHash gate differs; the oracle wins.
    let doc =
        ok("<!DOCTYPE a [<!ATTLIST b p:d CDATA \"1\"><!ENTITY e \"<b p:d='2'/>\">]><a>&e;</a>");
    let root = root_element(&doc);
    let b = doc.children(root)[0];
    assert_eq!(doc.attributes(b).len(), 1);
    assert_eq!(doc.get(doc.attributes(b)[0]).name, "p:d");
    assert_eq!(doc.get(doc.attributes(b)[0]).value.as_deref(), Some("2"));
    // An undefined-prefix DEFAULT alone is TOLERATED (ERROR level, not FATAL).
    let doc = ok("<!DOCTYPE a [<!ATTLIST a p:d CDATA \"1\">]><a/>");
    let a = root_element(&doc);
    assert_eq!(doc.attributes(a).len(), 1);
    assert_eq!(doc.get(doc.attributes(a)[0]).name, "p:d");
    assert_eq!(doc.get(doc.attributes(a)[0]).value.as_deref(), Some("1"));

    let doc = ok("<!DOCTYPE a [<!ATTLIST b p:d CDATA \"1\"><!ENTITY e \"<b/>\">]><a>&e;</a>");
    let root = root_element(&doc);
    let b = doc.children(root)[0];
    assert_eq!(doc.attributes(b).len(), 1);
    assert_eq!(doc.get(doc.attributes(b)[0]).name, "p:d");
    assert_eq!(doc.get(doc.attributes(b)[0]).value.as_deref(), Some("1"));
}

#[test]
fn special_attr_default_inserted_normalized() {
    // A non-CDATA default value was normalized at declaration time
    // (parser.c:6068) and is inserted verbatim.
    let doc = ok("<!DOCTYPE a [<!ATTLIST a i IDREF \"  r   1  \">]><a/>");
    assert_eq!(
        doc.get(doc.attributes(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("r 1")
    );
}

#[test]
fn dtd_external_ids() {
    let (_, dtd) = parse_dtd("<!DOCTYPE a SYSTEM \"a.dtd\"><a/>");
    assert!(dtd.has_external_subset);
    let (_, dtd) = parse_dtd("<!DOCTYPE a PUBLIC \"pid\" \"a.dtd\"><a/>");
    assert!(dtd.has_external_subset);
    let (_, dtd) = parse_dtd("<!DOCTYPE a><a/>");
    assert!(!dtd.has_external_subset);
    dtd_err("<!DOCTYPE a PUBLIC \"pid\"><a/>"); // strict: system literal required
    dtd_err("<!DOCTYPE a SYSTEM><a/>"); // SPACE_REQUIRED after 'SYSTEM'
    dtd_err("<!DOCTYPE a PUBLIC \"a<b\"><a/>"); // invalid pubid char
}

#[test]
fn dtd_notation_decls() {
    let (_, dtd) = parse_dtd("<!DOCTYPE a [<!NOTATION png SYSTEM \"png.exe\">]><a/>");
    assert_eq!(dtd.notations["png"], "png.exe");
    // Lenient ExternalID ([83]): PUBLIC without system literal is OK.
    ok("<!DOCTYPE a [<!NOTATION gif PUBLIC \"image/gif\">]><a/>");
    // No ExternalID at all: xmlParseExternalID returns NULL, accepted —
    // but the space after the name is still required (parser.c:5390).
    ok("<!DOCTYPE a [<!NOTATION x >]><a/>");
    dtd_err("<!DOCTYPE a [<!NOTATION x>]><a/>"); // SPACE_REQUIRED after the name
    dtd_err("<!DOCTYPE a [<!NOTATION png \"x\">]><a/>"); // NOTATION_NOT_FINISHED
}

#[test]
fn dtd_attlist_errors() {
    dtd_err("<!DOCTYPE a [<!ATTLIST a b>]><a/>"); // SPACE_REQUIRED after attr name
    dtd_err("<!DOCTYPE a [<!ATTLIST a b CDATA>]><a/>"); // SPACE_REQUIRED after type
    dtd_err("<!DOCTYPE a [<!ATTLIST a b CDATA \"x\"y>]><a/>"); // SPACE_REQUIRED after default
    dtd_err("<!DOCTYPE a [<!ATTLIST 5>]><a/>"); // NAME_REQUIRED
    ok("<!DOCTYPE a [<!ATTLIST a>]><a/>"); // zero attributes is legal
}

#[test]
fn id_declared_in_dtd() {
    // REC/test-5.2-10: the stylesheet matches id("W11").
    let doc = ok("<!DOCTYPE doc [<!ELEMENT para (#PCDATA)>\
             <!ATTLIST para label ID #IMPLIED>]>\
             <doc><para label=\"W11\">Failed</para></doc>");
    let para = doc.children(root_element(&doc))[0];
    let label = doc.attribute(para, "label").unwrap();
    assert_eq!(id_attr(&doc, "W11"), Some(label));
    assert_eq!(doc.get(label).value.as_deref(), Some("W11"));
    // An unregistered value finds nothing.
    assert_eq!(id_attr(&doc, "nope"), None);
}

#[test]
fn id_at_any_depth() {
    let doc = ok("<!DOCTYPE r [<!ATTLIST c id ID #IMPLIED>]>\
             <r><a><c id=\"deep\"/></a></r>");
    let c = doc.children(doc.children(root_element(&doc))[0])[0];
    assert_eq!(id_attr(&doc, "deep"), Some(doc.attribute(c, "id").unwrap()));
}

#[test]
fn xml_id_registered_without_dtd() {
    // SAX2.c:2098 needs no DTD; the `xml` prefix is predefined.
    let doc = ok("<doc xml:id=\"x\"/>");
    let d = root_element(&doc);
    let attr = doc.attribute(d, "id").unwrap();
    assert_eq!(id_attr(&doc, "x"), Some(attr));
    // Also with a DTD present, and a non-NCName value (the xmlErrId
    // warning is XML_ERR_ERROR level — not fatal — and is ignored).
    let doc = ok("<!DOCTYPE doc [<!ELEMENT doc EMPTY>]><doc xml:id=\"not an ncname\"/>");
    let d = root_element(&doc);
    assert_eq!(
        id_attr(&doc, "not an ncname"),
        Some(doc.attribute(d, "id").unwrap())
    );
}

#[test]
fn id_empty_value_not_registered() {
    // xmlAddIDInternal refuses value[0] == 0 (valid.c:2190).
    let doc = ok("<!DOCTYPE a [<!ATTLIST a id ID #IMPLIED>]><a id=\"\"/>");
    assert_eq!(id_attr(&doc, ""), None);
    let doc = ok("<a xml:id=\"\"/>");
    assert_eq!(id_attr(&doc, ""), None);
}

#[test]
fn id_duplicate_first_wins() {
    // A duplicate ID is a non-fatal warning; the first registration stays.
    let doc = ok("<!DOCTYPE d [<!ATTLIST e id ID #IMPLIED>]>\
             <d><e id=\"same\"/><e id=\"same\"/></d>");
    let d = root_element(&doc);
    let kids = doc.children(d);
    let first = doc.attribute(kids[0], "id").unwrap();
    let second = doc.attribute(kids[1], "id").unwrap();
    assert_ne!(first, second);
    assert_eq!(id_attr(&doc, "same"), Some(first));
}

#[test]
fn idref_registered_not_id() {
    let doc = ok("<!DOCTYPE d [<!ATTLIST e see IDREF #IMPLIED>]>\
             <d><e see=\"target\"/><e see=\"target\"/></d>");
    let d = root_element(&doc);
    let kids = doc.children(d);
    // Refs accumulate (xmlAddRef has no duplicate check) and are NOT ids.
    assert_eq!(id_attr(&doc, "target"), None);
    assert_eq!(
        doc.get_refs("target"),
        &[
            doc.attribute(kids[0], "see").unwrap(),
            doc.attribute(kids[1], "see").unwrap()
        ][..]
    );
    // IDREFS behaves the same.
    let doc = ok("<!DOCTYPE d [<!ATTLIST e see IDREFS #IMPLIED>]><d><e see=\"a b\"/></d>");
    assert_eq!(doc.get_refs("a b").len(), 1);
}

#[test]
fn idref_empty_value_registered() {
    // xmlAddRef has no empty-value check (unlike xmlAddIDInternal).
    let doc = ok("<!DOCTYPE d [<!ATTLIST e see IDREF #IMPLIED>]><d><e see=\"\"/></d>");
    let e = doc.children(root_element(&doc))[0];
    assert_eq!(doc.get_refs(""), &[doc.attribute(e, "see").unwrap()][..]);
}

#[test]
fn no_dtd_means_no_registration() {
    // Without a DTD only xml:id registers (SAX2.c:2098 needs no DTD;
    // xmlIsID/xmlIsRef bail out when intSubset and extSubset are NULL).
    let doc = ok("<doc id=\"x\" see=\"y\"/>");
    assert_eq!(id_attr(&doc, "x"), None);
    assert!(doc.get_refs("y").is_empty());
    // A DOCTYPE without an internal subset behaves the same.
    let doc = ok("<!DOCTYPE doc><doc id=\"x\"/>");
    assert_eq!(id_attr(&doc, "x"), None);
}

#[test]
fn id_prefixed_attlist_bound_prefix() {
    // general/bug-163: the DTD declares `myns:id` and the document binds
    // myns; both the raw and the split QName lookups agree here.
    let doc = ok(
        "<!DOCTYPE my-root [<!ATTLIST my-root myns:id ID #IMPLIED>]>\
             <my-root xmlns:myns=\"uri\" myns:id=\"indexme\" some-attr=\"findme\"/>",
    );
    let r = root_element(&doc);
    assert_eq!(
        id_attr(&doc, "indexme"),
        Some(doc.attribute(r, "id").unwrap())
    );
    assert_eq!(id_attr(&doc, "findme"), None);
}

#[test]
fn id_default_attribute_registered() {
    // DTDATTR-inserted defaults go through the same registration
    // (XML_COMPLETE_ATTRS keeps them in the atts array, parser.c:13228).
    let doc = ok("<!DOCTYPE para [<!ATTLIST para label ID \"W11\">]><para/>");
    let para = root_element(&doc);
    let label = doc.attribute(para, "label").unwrap();
    assert_eq!(doc.get(label).value.as_deref(), Some("W11"));
    assert_eq!(id_attr(&doc, "W11"), Some(label));
}

#[test]
fn external_subset_declarations_apply() {
    let dir = scratch("ext_subset");
    // The base is a document FILE URI (xmlResolvePath strips the last
    // segment — uri.c:1911-1913), not a bare directory.
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    write_file(
        &dir,
        "t.dtd",
        "<!ELEMENT a EMPTY><!ATTLIST a x CDATA \"d\"><!ENTITY e \"v\">",
    );
    let (doc, dtd) = parse_at_ok("<!DOCTYPE a SYSTEM \"t.dtd\"><a/>", dir_str);
    assert!(dtd.has_external_subset);
    assert!(matches!(&dtd.entities["e"], EntityDecl::InternalGeneral(v) if v == "v"));
    // The external ATTLIST default is inserted at start-tag time (DTDATTR).
    let a = root_element(&doc);
    let x = doc.attribute(a, "x").unwrap();
    assert_eq!(doc.get(x).value.as_deref(), Some("d"));
    // PUBLIC + SYSTEM also loads (the gate is the system id, SAX2.c:277).
    write_file(&dir, "p.dtd", "<!ATTLIST a y CDATA \"p\">");
    let (doc, _) = parse_at_ok("<!DOCTYPE a PUBLIC \"pid\" \"p.dtd\"><a/>", dir_str);
    let a = root_element(&doc);
    assert_eq!(
        doc.get(doc.attribute(a, "y").unwrap()).value.as_deref(),
        Some("p")
    );
}

#[test]
fn external_subset_garbage_and_eof_rules() {
    let dir = scratch("ext_garbage");
    // The base is a document FILE URI (xmlResolvePath strips the last
    // segment — uri.c:1911-1913), not a bare directory.
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // Garbage in the external subset: EXT_SUBSET_NOT_FINISHED fatal.
    write_file(&dir, "bad.dtd", "oops");
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"bad.dtd\"><a/>", dir_str);
    assert!(m.contains("EXT_SUBSET_NOT_FINISHED"), "{m}");
    // EOF is a CLEAN break (parser.c:7095 + xmlParserCheckEOF silent at
    // EOF, parserInternals.c:671) — no error at the end of the input.
    write_file(&dir, "eof.dtd", "<!ELEMENT a EMPTY>");
    parse_at_ok("<!DOCTYPE a SYSTEM \"eof.dtd\"><a/>", dir_str);
    // An empty subset file is fine too.
    write_file(&dir, "empty.dtd", "");
    parse_at_ok("<!DOCTYPE a SYSTEM \"empty.dtd\"><a/>", dir_str);
}

#[test]
fn external_subset_text_decl_rules() {
    let dir = scratch("ext_textdecl");
    // The base is a document FILE URI (xmlResolvePath strips the last
    // segment — uri.c:1911-1913), not a bare directory.
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // The EncodingDecl is REQUIRED in a TextDecl (2.11.9 parser.c:6953,
    // probed): '<?xml ?>' without encoding= is MISSING_ENCODING even with
    // the version omitted — the version is optional, the encoding is not.
    write_file(&dir, "td.dtd", "<?xml ?>\n<!ELEMENT a EMPTY>");
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"td.dtd\"><a/>", dir_str);
    assert!(m.contains("MISSING_ENCODING"), "{m}");
    // Version present: a blank AFTER it is required (no '?>' shortcut,
    // 2.11.9 parser.c:6933-6936) — '<?xml version="1.0"?>' is fatal.
    write_file(&dir, "td2.dtd", "<?xml version=\"1.0\"?>");
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"td2.dtd\"><a/>", dir_str);
    assert!(m.contains("SPACE_REQUIRED"), "{m}");
    // '<?xml' without the trailing blank is XMLDECL_NOT_STARTED — even
    // '<?xml-stylesheet' hits the TextDecl path (2.11.9 parser.c:7011).
    write_file(&dir, "td3.dtd", "<?xml-stylesheet href=\"x.xsl\"?>");
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"td3.dtd\"><a/>", dir_str);
    assert!(m.contains("XMLDECL_NOT_STARTED"), "{m}");
    // Encoding decl accepted, with and without the version.
    write_file(
        &dir,
        "td4.dtd",
        "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>",
    );
    parse_at_ok("<!DOCTYPE a SYSTEM \"td4.dtd\"><a/>", dir_str);
    write_file(&dir, "td6.dtd", "<?xml encoding=\"UTF-8\"?>");
    parse_at_ok("<!DOCTYPE a SYSTEM \"td6.dtd\"><a/>", dir_str);
    // EOF right after the version+blank: no encoding keyword →
    // MISSING_ENCODING (probed), not XMLDECL_NOT_FINISHED.
    write_file(&dir, "td5.dtd", "<?xml version=\"1.0\" ");
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"td5.dtd\"><a/>", dir_str);
    assert!(m.contains("MISSING_ENCODING"), "{m}");
    // Garbage where '?>' belongs is still XMLDECL_NOT_FINISHED.
    write_file(&dir, "td7.dtd", "<?xml encoding=\"UTF-8\" junk");
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"td7.dtd\"><a/>", dir_str);
    assert!(m.contains("XMLDECL_NOT_FINISHED"), "{m}");
}

#[test]
fn dtdattr_off_drops_plain_defaults_keeps_ns_defaults() {
    // DTDATTR gates the PLAIN defaults (SAX2.c:2372 trims the atts array
    // by nb_defaulted); namespace defaults go into the namespace table
    // with no gate (parser.c:9527-9550) and are inserted regardless.
    let off = ParseOptions {
        dtdattr: false,
        ..XSLT_PARSE_OPTIONS
    };
    let doc = parse_at(
        "<!DOCTYPE a [<!ATTLIST a defatt CDATA \"SUCCESS\">]><a/>".as_bytes(),
        None,
        off,
    )
    .unwrap();
    assert!(doc.attributes(root_element(&doc)).is_empty());

    let doc = parse_at(
        "<!DOCTYPE a [<!ATTLIST a xmlns:b CDATA \"urn:b\">]><a/>".as_bytes(),
        None,
        off,
    )
    .unwrap();
    assert_eq!(
        doc.resolve_namespace(root_element(&doc), "b"),
        Some("urn:b")
    );

    // Baseline: with DTDATTR the plain default is there.
    let doc = parse_at(
        "<!DOCTYPE a [<!ATTLIST a defatt CDATA \"SUCCESS\">]><a/>".as_bytes(),
        None,
        XSLT_PARSE_OPTIONS,
    )
    .unwrap();
    assert_eq!(doc.attributes(root_element(&doc)).len(), 1);
}

#[test]
fn dtdload_off_skips_external_subset() {
    // Without DTDLOAD the DOCTYPE is still parsed but the SYSTEM file is
    // never read (xmlSAX2ExternalSubset, SAX2.c:377) — its declarations
    // stay invisible.
    let dir = scratch("m03e_dtdload");
    write_file(
        &dir,
        "sub.dtd",
        "<!ATTLIST a x CDATA \"1\"><!ENTITY e \"v\">",
    );
    let base = dir.join("doc.xml");
    let base_str = base.to_str().unwrap().to_string();
    let off = ParseOptions {
        dtdload: false,
        ..XSLT_PARSE_OPTIONS
    };

    let doc = parse_at(
        "<!DOCTYPE a SYSTEM \"sub.dtd\"><a/>".as_bytes(),
        Some(&base_str),
        off,
    )
    .unwrap();
    assert!(doc.attributes(root_element(&doc)).is_empty());
    // The subset's entity declaration is invisible → &e; is undeclared —
    // but the SYSTEM id already set has_external_subset (before the load),
    // so the reference is TOLERATED and contributes nothing.
    let doc = parse_at(
        "<!DOCTYPE a SYSTEM \"sub.dtd\"><a>&e;</a>".as_bytes(),
        Some(&base_str),
        off,
    )
    .unwrap();
    assert_eq!(doc.string_value(root_element(&doc)), "");

    // With DTDLOAD both work.
    let doc = parse_at(
        "<!DOCTYPE a SYSTEM \"sub.dtd\"><a/>".as_bytes(),
        Some(&base_str),
        XSLT_PARSE_OPTIONS,
    )
    .unwrap();
    assert_eq!(doc.attributes(root_element(&doc)).len(), 1);
    let doc = parse_at(
        "<!DOCTYPE a SYSTEM \"sub.dtd\"><a>&e;</a>".as_bytes(),
        Some(&base_str),
        XSLT_PARSE_OPTIONS,
    )
    .unwrap();
    assert_eq!(doc.string_value(root_element(&doc)), "v");
}

// -- %pe; at declaration boundaries in the external subset ------------------
// xmlSkipBlankChars' slow path (2.11.9 parser.c:2151-2204) runs with
// expandPE inside the external subset (ctxt->external = 1, parser.c:7033)
// and inside a spliced PE (inputNr != 1), so every SKIP_BLANKS at a DTD
// declaration boundary expands parameter references there — in the
// document's own input (internal subset, DOCTYPE prolog) it does not.

/// Writes one external-subset case (DTD + document) into a scratch dir and
/// returns the document's base URI string for [`parse_at_ok`] / [`parse_at_err`].
fn ext_dtd_case(name: &str, dtd: &str, doc: &str) -> String {
    let dir = scratch(name);
    write_file(&dir, "t.dtd", dtd);
    write_file(&dir, "doc.xml", doc);
    dir.join("doc.xml").to_str().unwrap().to_string()
}

#[test]
fn pe_expands_at_element_attlist_notation_entity_names() {
    // Probed (judge, libxml2 2.11.9): %pe; expands at the ELEMENT, ATTLIST,
    // NOTATION and ENTITY declaration name positions in an external subset;
    // parsing continues with the declarations after it.
    let dtd = concat!(
        "<!ENTITY % nm \"elem\">\n",
        "<!ELEMENT %nm; EMPTY>\n",
        "<!ENTITY % an \"att\">\n",
        "<!ATTLIST %nm; %an; CDATA #IMPLIED>\n",
        "<!ENTITY % nn \"note\">\n",
        "<!NOTATION %nn; SYSTEM \"http://x/note\">\n",
        "<!ENTITY % gg \"ged\">\n",
        "<!ENTITY %gg; \"hello\">\n",
    );
    let base = ext_dtd_case(
        "pe_decl_names",
        dtd,
        "<?xml version=\"1.0\"?>\n<!DOCTYPE elem SYSTEM \"t.dtd\"><elem att=\"1\"/>\n",
    );
    let doc_text = "<?xml version=\"1.0\"?>\n<!DOCTYPE elem SYSTEM \"t.dtd\"><elem att=\"1\"/>\n";
    let (_, dtd_model) = parse_at_ok(doc_text, &base);
    assert!(dtd_model.has_perefs);
    // The ATTLIST landed under the PE-expanded element name with the
    // PE-expanded attribute name.
    assert_eq!(dtd_model.attlists.len(), 1);
    assert_eq!(dtd_model.attlists[0].element, "elem");
    assert_eq!(dtd_model.attlists[0].attrs[0].name, "att");
    assert_eq!(
        dtd_model
            .special
            .get(&("elem".to_string(), "att".to_string())),
        Some(&AttrType::CData)
    );
    // The notation landed under its PE-expanded name.
    assert_eq!(
        dtd_model.notations.get("note").map(String::as_str),
        Some("http://x/note")
    );
    // `<!ENTITY %gg; "hello">` with PE gg = "ged": the % at the post-ENTITY
    // position is consumed by the boundary skip's PE expansion, so the PE's
    // replacement text ("ged") becomes a GENERAL entity's name (probed e1:
    // the judge accepts this cleanly).
    assert!(matches!(
        &dtd_model.entities["ged"],
        EntityDecl::InternalGeneral(v) if v == "hello"
    ));
}

#[test]
fn pe_expands_at_attribute_type_and_fixed_default() {
    // Probed p4/p5b: a PE expands as an attribute TYPE keyword and as a
    // #FIXED default value. The value's quotes must be literal — a PE whose
    // value carries `&quot;` splices it RAW and the AttValue then fails
    // (probed p5: the judge exits 6), so this uses single quotes.
    let dtd = concat!(
        "<!ENTITY % ty \"CDATA\">\n",
        "<!ENTITY % dv \"'v'\">\n",
        "<!ATTLIST root x %ty; #IMPLIED y CDATA #FIXED %dv;>\n",
    );
    let base = ext_dtd_case(
        "pe_decl_type_default",
        dtd,
        "<?xml version=\"1.0\"?>\n<!DOCTYPE root SYSTEM \"t.dtd\"><root/>\n",
    );
    let doc_text = "<?xml version=\"1.0\"?>\n<!DOCTYPE root SYSTEM \"t.dtd\"><root/>\n";
    let (doc, dtd_model) = parse_at_ok(doc_text, &base);
    assert_eq!(
        dtd_model
            .special
            .get(&("root".to_string(), "x".to_string())),
        Some(&AttrType::CData)
    );
    assert_eq!(
        dtd_model.attlists[0].attrs[1].default,
        AttrDefault::Fixed("v".into())
    );
    assert_eq!(
        dtd_model.defaults,
        vec![("root".to_string(), "y".to_string(), "v".to_string())]
    );
    // The #FIXED default is inserted at start-tag time.
    let root = root_element(&doc);
    assert_eq!(
        doc.get(doc.attribute(root, "y").unwrap()).value.as_deref(),
        Some("v")
    );
}

#[test]
fn pe_satisfies_space_required_without_a_literal_blank() {
    // Probed p8/p10: a PE expansion counts as a skipped blank, so
    // `<!ELEMENT%nm; EMPTY>` (no literal blank) parses, and a PE value with
    // a LEADING blank still leaves the parser on the element name.
    let base = ext_dtd_case(
        "pe_decl_nospace",
        concat!(
            "<!ENTITY % nm \"elem\">\n",
            "<!ENTITY % bl \" elem\">\n",
            "<!ELEMENT%nm; EMPTY>\n",
            "<!ELEMENT %bl; EMPTY>\n",
        ),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE elem SYSTEM \"t.dtd\"><elem/>\n",
    );
    parse_at_ok(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE elem SYSTEM \"t.dtd\"><elem/>\n",
        &base,
    );
}

#[test]
fn pe_at_declaration_names_is_fatal_in_the_internal_subset() {
    // Probed p9: the document's own input takes the FAST path (expandPE = 0,
    // parser.c:2152/2161) — '%' is not expanded, xmlParseName refuses it and
    // the judge answers "no name for Element".
    let m = parse_at_err(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE root [<!ENTITY % nm \"root\"><!ELEMENT %nm; EMPTY>]>\n<root/>\n",
        "x",
    );
    assert!(m.contains("NAME_REQUIRED"), "{}", m);
}

#[test]
fn undeclared_pe_at_a_declaration_name_fails_in_the_external_subset() {
    // Probed p14: an undeclared %pe; in an external subset is a WARNING and
    // expands to NOTHING (has_external_subset is already set), but then the
    // declaration has no name where one is required — the parse fails on both
    // sides (the judge prints the warning and then errors).
    let base = ext_dtd_case(
        "pe_decl_undeclared",
        "<!ELEMENT %nope; EMPTY>\n",
        "<?xml version=\"1.0\"?>\n<!DOCTYPE elem SYSTEM \"t.dtd\"><elem/>\n",
    );
    let m = parse_at_err(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE elem SYSTEM \"t.dtd\"><elem/>\n",
        &base,
    );
    assert!(m.contains("SPACE_REQUIRED"), "{}", m);
}

#[test]
fn pe_with_space_after_percent_is_a_bad_pedcl_name() {
    // Probed e2: `<!ENTITY % nm; "hello">` — the '%' after ENTITY is the
    // PEDecl marker (the boundary skip breaks on '%' followed by a blank,
    // parser.c:2161), the name is "nm" and the stray ';' fails the
    // SPACE_REQUIRED check after the entity name. The judge answers exactly
    // "Space required after the entity name".
    let base = ext_dtd_case(
        "pe_pedcl_space",
        concat!("<!ENTITY % nm \"g\">\n", "<!ENTITY % nm; \"hello\">\n",),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE root SYSTEM \"t.dtd\"><root/>\n",
    );
    let m = parse_at_err(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE root SYSTEM \"t.dtd\"><root/>\n",
        &base,
    );
    assert!(m.contains("SPACE_REQUIRED"), "{}", m);
}

// -- %pe; inside content models in the external subset ---------------------- The content-model
// SKIP_BLANKS sites (2.11.9 parser.c:6561/6569 for the element decl, :6099/6146/6154 for mixed,
// :6230-6407 for children) are the same xmlSkipBlankChars slow path as the declaration boundaries,
// so `%pe;` inside `(...)` and mixed-content models expands in an external context (ctxt->external
// or inputNr > 1). Probed: the judge accepts every case below except the internal-subset one.

#[test]
fn pe_expands_inside_content_models() {
    // The l10n.dtd shape: a PE-in-PE element name, a nested group whose
    // members come from PEs, a mixed model, a sequence and a re-reference.
    let dtd = concat!(
        "<!ENTITY % prefix \"l\">\n",
        "<!ENTITY % i18n \"%prefix;:i18n\">\n",
        "<!ENTITY % l10n \"%prefix;:l10n\">\n",
        "<!ENTITY % child \"c\">\n",
        "<!ENTITY % sep \"|\">\n",
        "<!ELEMENT %i18n; ((%l10n;)+)>\n",
        "<!ELEMENT root (%child;%sep;%child;)*>\n",
        "<!ELEMENT mixed (#PCDATA|%child;)*>\n",
        "<!ELEMENT seq ((%child;, %child;)+)>\n",
    );
    let doc_text =
        "<?xml version=\"1.0\"?>\n<!DOCTYPE root SYSTEM \"t.dtd\"><root><c/><c/></root>\n";
    let base = ext_dtd_case("pe_content_model", dtd, doc_text);
    let (_, dtd_model) = parse_at_ok(doc_text, &base);
    assert!(dtd_model.has_perefs);
    // Without the expansion every model above would fail with
    // ELEMCONTENT_NOT_STARTED ('%' is not a name), so the parse succeeding
    // IS the proof; the DTD kept parsing the rest of the file after it.
    assert!(dtd_model.attlists.is_empty());
}

#[test]
fn pe_in_content_model_undeclared_expands_to_nothing() {
    // Probed K: an undeclared %pe; in an external subset is a warning that
    // expands to NOTHING, then the model has no name — ELEMCONTENT_NOT_STARTED
    // (the judge exits 6 too).
    let base = ext_dtd_case(
        "pe_content_model_undeclared",
        "<!ELEMENT root (%nope;)>\n",
        "<?xml version=\"1.0\"?>\n<!DOCTYPE root SYSTEM \"t.dtd\"><root/>\n",
    );
    let m = parse_at_err(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE root SYSTEM \"t.dtd\"><root/>\n",
        &base,
    );
    assert!(m.contains("ELEMCONTENT_NOT_STARTED"), "{}", m);
}

#[test]
fn pe_in_content_model_is_fatal_in_the_internal_subset() {
    // Probed D: the document's own input takes the fast path (expandPE = 0,
    // parser.c:2152) — '%' is not expanded inside a content model, the name
    // check fails. The judge rejects as well.
    let m = parse_at_err(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE root [<!ENTITY % c \"c\"><!ELEMENT root (%c;)>]><root/>\n",
        "x",
    );
    assert!(m.contains("ELEMCONTENT_NOT_STARTED"), "{}", m);
}

#[test]
fn a_parameter_entity_has_its_own_lines() {
    let text = "<!DOCTYPE r [\n<!ENTITY % a '<!--1-->\n<!--2-->\n\n'>\n%a;<!--5-->\n\
        <!ENTITY % b '%a;'>\n]>\n<r/>";
    let text = text.replace("'%a;'", "'\n\n'>%b;%a;<!ENTITY c ''");
    let doc = parse(text.as_bytes()).expect("well-formed");
    let doctype = doc.prolog.as_ref().unwrap().doctype.as_ref().unwrap();
    let comments: Vec<(&str, u32)> = doctype
        .internal
        .iter()
        .filter_map(|declaration| match declaration {
            Declaration::Comment(text, line) => Some((text.as_str(), *line)),
            _ => None,
        })
        .collect();
    assert_eq!(comments, [("1", 1), ("2", 2), ("5", 6), ("1", 1), ("2", 2)]);
    let root = doc.children(doc.root())[0];
    assert_eq!(doc.get(root).line, 11);
}
