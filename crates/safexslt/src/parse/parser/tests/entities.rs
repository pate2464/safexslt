//! Tests: entities.

use super::*;

#[test]
fn attribute_entity_expansion() {
    let doc = ok("<a x=\"&amp;&lt;&gt;&apos;&quot;\">t</a>");
    let a = root_element(&doc);
    assert_eq!(
        doc.get(doc.attributes(a)[0]).value.as_deref(),
        Some("&<>'\"")
    );
    // an undeclared entity in an attribute value is fatal without an
    // escape (no DTD here); with a subset/PE ref it is tolerated
    // (entity_undeclared_attribute_tolerated_with_external_subset).
    err("<a x=\"&foo;\">t</a>");
}

#[test]
fn text_merging_and_entities() {
    let doc = ok("<a>hello &amp; world</a>");
    let a = root_element(&doc);
    // the entity expansion merges into the surrounding text.
    assert_eq!(doc.children(a).len(), 1);
    assert_eq!(doc.string_value(a), "hello & world");

    let doc = ok("<a>a&#65;b&#x42;c</a>");
    let a = root_element(&doc);
    assert_eq!(doc.string_value(a), "aAbBc");
}

#[test]
fn charref_validation() {
    ok("<a>&#65;</a>");
    ok("<a>&#x41;</a>");
    ok("<a>&#32;</a>");
    err("<a>&#0;</a>");
    err("<a>&#8;</a>");
    err("<a>&#;</a>");
    err("<a>&#xD800;</a>");
    err("<a>&#xFFFE;</a>");
    err("<a>&#x110000;</a>");
    err("<a>&#41x;</a>"); // semicolon must follow immediately
    err("<a>&#X41;</a>"); // only lowercase 'x' is hex
}

#[test]
fn malformed_qname_fallback() {
    // main document: NS_ERR_QNAME is ERROR-level → TOLERATED, libxml2 logs
    // to stderr but continues parsing. libxml2 keeps a fallback name with
    // no prefix — the serialization is the full qualified name, which our
    // (None, whole name) reproduces.
    let doc = ok("<a:b:c/>");
    let a = root_element(&doc);
    assert_eq!(doc.get(a).name, "a:b:c");
    assert_eq!(doc.namespace_uri(a), None);

    let doc = ok("<:foo/>");
    let a = root_element(&doc);
    assert_eq!(doc.get(a).name, ":foo");
    assert_eq!(doc.namespace_uri(a), None);

    let doc = ok("<a:/>");
    let a = root_element(&doc);
    assert_eq!(doc.get(a).name, "a:");
    assert_eq!(doc.namespace_uri(a), None);

    let doc = ok("<a a:b:c=\"1\"/>");
    let a = root_element(&doc);
    let attr = doc.attributes(a)[0];
    assert_eq!(doc.get(attr).name, "a:b:c");
    assert_eq!(doc.namespace_uri(attr), None);

    let doc = ok("<a :foo=\"1\"/>");
    let a = root_element(&doc);
    let attr = doc.attributes(a)[0];
    assert_eq!(doc.get(attr).name, ":foo");
    assert_eq!(doc.namespace_uri(attr), None);

    // inside entity content the error is tolerated and libxml2
    // keeps a fallback name with no prefix — the serialization is the
    // full qualified name, which our (None, whole name) reproduces.
    let doc = ok("<!DOCTYPE a [<!ENTITY e \"<a:b:c>MID</a:b:c>\">]><a>&e;</a>");
    let a = root_element(&doc);
    let e = doc.children(a)[0];
    assert_eq!(doc.get(e).name, "a:b:c");
    assert_eq!(doc.namespace_uri(e), None);
    // the end tag matches the fallback name (parser.c:8866 compares the
    // whole consumed name), so the document is accepted.
    let doc = ok("<!DOCTYPE a [<!ENTITY e \"<:foo/>\">]><a>&e;</a>");
    let a = root_element(&doc);
    assert_eq!(doc.get(doc.children(a)[0]).name, ":foo");
}

#[test]
fn dtd_defaults_apply_in_entity_content() {
    // DTD default attributes (plain and namespace) apply to entity-built
    // elements exactly as in the main document (DTDATTR).
    // Oracle probes: default_attr_entity -> <a><z def="v"/></a>,
    // ns_default_entity -> <a><z xmlns:d="urn:d"/></a>,
    // default_suppressed_entity -> <a><z def="x"/></a>.
    let doc = ok("<!DOCTYPE a [<!ATTLIST z def CDATA \"v\"><!ENTITY e \"<z/>\">]><a>&e;</a>");
    let z = doc.children(root_element(&doc))[0];
    assert_eq!(doc.attributes(z).len(), 1);
    assert_eq!(doc.get(doc.attributes(z)[0]).name, "def");
    assert_eq!(doc.get(doc.attributes(z)[0]).value.as_deref(), Some("v"));
    let doc =
        ok("<!DOCTYPE a [<!ATTLIST z xmlns:d CDATA \"urn:d\"><!ENTITY e \"<z/>\">]><a>&e;</a>");
    let z = doc.children(root_element(&doc))[0];
    assert_eq!(doc.resolve_namespace(z, "d"), Some("urn:d"));
    // an explicit attribute still suppresses the default in entity content
    let doc =
        ok("<!DOCTYPE a [<!ATTLIST z def CDATA \"v\"><!ENTITY e \"<z def='x'/>\">]><a>&e;</a>");
    let z = doc.children(root_element(&doc))[0];
    assert_eq!(doc.attributes(z).len(), 1);
    assert_eq!(doc.get(doc.attributes(z)[0]).value.as_deref(), Some("x"));
}

#[test]
fn dtdattr_default_value_entities() {
    // DTD att-values expand charrefs/predefined/declared entities at
    // declaration time; the default is inserted verbatim.
    let doc = ok("<!DOCTYPE a [<!ENTITY e \"x\"><!ATTLIST a b CDATA \"&e;\">]><a/>");
    assert_eq!(
        doc.get(doc.attributes(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("x")
    );
}

#[test]
fn special_attr_charref_space_rules() {
    // A &#32; charref follows the same inSpace rules as a literal space
    // (parser.c:4190-4195); other charrefs are inserted verbatim and are
    // not whitespace (parser.c:4196-4199).
    let doc = ok("<!DOCTYPE a [<!ATTLIST a i ID #IMPLIED>]><a i=\"&#32;x&#32;y&#32;\"/>");
    assert_eq!(
        doc.get(doc.attributes(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("x y")
    );
    let doc = ok("<a i=\"&#32;x&#32;y&#32;\"/>");
    assert_eq!(
        doc.get(doc.attributes(root_element(&doc))[0])
            .value
            .as_deref(),
        Some(" x y ")
    );
    let doc = ok("<!DOCTYPE a [<!ATTLIST a i ID #IMPLIED>]><a i=\"&#9;x\"/>");
    assert_eq!(
        doc.get(doc.attributes(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("\tx")
    );
}

#[test]
fn dtd_entity_decls() {
    let (_, dtd) = parse_dtd(
        "<!DOCTYPE a [<!ENTITY e \"v\"><!ENTITY % pe \"w\">\
                            <!ENTITY f SYSTEM \"f.dtd\"><!ENTITY g SYSTEM \"g.dtd\" NDATA png>\
                            <!ENTITY % pe2 SYSTEM \"pe2.dtd\">]><a/>",
    );
    assert!(matches!(&dtd.entities["e"], EntityDecl::InternalGeneral(v) if v == "v"));
    assert!(matches!(&dtd.parameters["pe"], EntityDecl::InternalParameter(v) if v == "w"));
    assert!(matches!(
        &dtd.entities["f"],
        EntityDecl::ExternalGeneralParsed { uri: Some(u), .. } if u == "f.dtd"
    ));
    assert!(matches!(
        &dtd.entities["g"],
        EntityDecl::ExternalGeneralUnparsed { notation, .. } if notation == "png"
    ));
    assert!(matches!(
        &dtd.parameters["pe2"],
        EntityDecl::ExternalParameter { .. }
    ));

    dtd_err("<!DOCTYPE a [<!ENTITY e>]><a/>"); // VALUE_REQUIRED
    dtd_err("<!DOCTYPE a [<!ENTITY e \"open>]><a/>"); // ENTITY_NOT_FINISHED
    dtd_err("<!DOCTYPE a [<!ENTITY e \"x\" junk>]><a/>"); // ENTITY_NOT_FINISHED
    dtd_err("<!DOCTYPE a [<!ENTITY e SYSTEM \"f#frag\">]><a/>"); // URI_FRAGMENT
}

#[test]
fn dtd_entity_value_rules() {
    // charrefs expand; general refs (incl. predefined) stay raw `&name;`.
    let (_, dtd) = parse_dtd("<!DOCTYPE a [<!ENTITY e \"a&#65;b&amp;c\">]><a/>");
    assert!(matches!(
        &dtd.entities["e"],
        EntityDecl::InternalGeneral(v) if v == "aAb&amp;c"
    ));
    // '%' inside an entity value is fatal in the internal subset.
    dtd_err("<!DOCTYPE a [<!ENTITY % pe \"%x;\">]><a/>");
    // malformed charref
    dtd_err("<!DOCTYPE a [<!ENTITY e \"a&#;\">]><a/>");
    // unterminated value
    dtd_err("<!DOCTYPE a [<!ENTITY e \"open>]><a/>");
}

#[test]
fn dtd_perefs() {
    // A declared internal parameter entity is spliced into the subset.
    let (doc, dtd) = parse_dtd("<!DOCTYPE a [<!ENTITY % pe \"<!ELEMENT b EMPTY>\">%pe;]><a/>");
    assert!(dtd.has_perefs);
    assert_eq!(doc.children(doc.root()).len(), 1);
    // ']' inside a spliced PE is not the subset terminator → fatal.
    dtd_err("<!DOCTYPE a [<!ENTITY % pe \"]\">%pe;]><a/>");
    // The FIRST undeclared PE is FATAL without an external subset — 2.11.9
    // sets hasPErefs at the END of xmlParsePEReference (parser.c:8052),
    // after the check (:7946) (probed).
    dtd_err("<!DOCTYPE a [%missing;]><a/>");
    // ... but a reference AFTER any completed one sees hasPErefs=1 →
    // tolerated (warning, expands to nothing), even without a subset.
    let (_, dtd) = parse_dtd("<!DOCTYPE a [<!ENTITY % pe \"\" >%pe;%missing;]><a/>");
    assert!(dtd.has_perefs);
    dtd_err("<!DOCTYPE a [%pe]><a/>"); // PEREF_SEMICOL_MISSING
}

#[test]
fn dtd_att_value_entity_expansion() {
    // Declared internal general entities expand recursively.
    let (_, dtd) = parse_dtd("<!DOCTYPE a [<!ENTITY e \"x\"><!ATTLIST a b CDATA \"&e;\">]><a/>");
    assert_eq!(dtd.attlists[0].attrs[0].default.value(), Some("x"));
    let (_, dtd) = parse_dtd(
        "<!DOCTYPE a [<!ENTITY e \"1\"><!ENTITY f \"&e;2\">\
                            <!ATTLIST a b CDATA \"&f;\">]><a/>",
    );
    assert_eq!(dtd.attlists[0].attrs[0].default.value(), Some("12"));

    // An undeclared entity in a DTD attribute value: FATAL only without an
    // escape — no subset, no PE ref.
    dtd_err("<!DOCTYPE a [<!ATTLIST a b CDATA \"&nope;\">]><a/>");
    // ... TOLERATED with an external subset: the reference
    // contributes nothing, so the default is the empty string. A MISSING
    // subset file counts too (has_external_subset is set before the load).
    let (_, dtd) = parse_dtd("<!DOCTYPE a SYSTEM \"a.dtd\" [<!ATTLIST a b CDATA \"&nope;\">]><a/>");
    assert_eq!(dtd.attlists[0].attrs[0].default.value(), Some(""));
    // ... but standalone="yes" wins over the subset (probe p8's rule).
    dtd_err(
        "<?xml version=\"1.0\" standalone=\"yes\"?><!DOCTYPE a SYSTEM \"a.dtd\" \
                 [<!ATTLIST a b CDATA \"&nope;\">]><a/>",
    );

    // Entity loop.
    dtd_err(
        "<!DOCTYPE a [<!ENTITY e \"&f;\"><!ENTITY f \"&e;\">\
                 <!ATTLIST a b CDATA \"&e;\">]><a/>",
    );
    // '<' inside an entity used in an attribute value (parser.c:3884).
    dtd_err("<!DOCTYPE a [<!ENTITY e \"<\"><!ATTLIST a b CDATA \"&e;\">]><a/>");
    // Literal '<' in the attribute value itself.
    dtd_err("<!DOCTYPE a [<!ATTLIST a b CDATA \"<\">]><a/>");
}

#[test]
fn entity_and_cdata_types_not_registered() {
    // The non-validating path registers only ID and IDREF/IDREFS;
    // ENTITY and CDATA declarations are registered nowhere.
    let doc = ok("<!DOCTYPE d [<!ATTLIST e x ENTITY \"n\">]>\
             <d><e x=\"target\"/></d>");
    assert_eq!(id_attr(&doc, "target"), None);
    assert!(doc.get_refs("target").is_empty());
    let doc = ok("<!DOCTYPE d [<!ATTLIST e x CDATA #IMPLIED>]><d><e x=\"target\"/></d>");
    assert_eq!(id_attr(&doc, "target"), None);
    assert!(doc.get_refs("target").is_empty());
}

// -- Parameter references inside entity values ---------------- The judge's rules are libxml2
// 2.11.9 (release-src), NOT the vendored third_party/libxml2 (2.16.0): xmlParseEntityValue
// (parser.c:3735) is a raw copy (first pass), a syntax pre-check (:3822-3850) and the
// xmlStringDecodeEntitiesInt substitution walk (:2605). Probed
// in2/in3/in9/in11/in13/in14/in16/in17/in18.

#[test]
fn entity_value_pe_chain_expands() {
    let dir = scratch("ev_chain");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // probe in3: %pe; inside an entity value expands the declared PE, and
    // the result reaches the document through a general reference.
    write_file(
        &dir,
        "v.dtd",
        "<!ENTITY % p1 \"he\"><!ENTITY % p2 \"%p1;llo\"><!ENTITY g \"%p2;\">",
    );
    let (doc, dtd) = parse_at_ok("<!DOCTYPE a SYSTEM \"v.dtd\"><a>&g;</a>", dir_str);
    assert!(matches!(&dtd.entities["g"], EntityDecl::InternalGeneral(v) if v == "hello"));
    assert_eq!(doc.string_value(root_element(&doc)), "hello");
    // charrefs expand and general refs stay raw on this road too — the
    // mirror of dtd_entity_value_rules for the external path.
    write_file(&dir, "c.dtd", "<!ENTITY h \"a&#x41;b&amp;c\">");
    let (_, dtd) = parse_at_ok("<!DOCTYPE a SYSTEM \"c.dtd\"><a/>", dir_str);
    assert!(matches!(&dtd.entities["h"], EntityDecl::InternalGeneral(v) if v == "aAb&amp;c"));
}

#[test]
fn entity_value_undeclared_pe_continues() {
    let dir = scratch("ev_undecl");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // probe in13: a tolerated undeclared %pe; expands to NOTHING and the
    // walk CONTINUES after it (2.11.9 parser.c:2725 skips the block) —
    // "a%nope;b" gives "ab", not "a". hasPErefs is set at the END of the
    // reference (:8249), tolerated references included.
    write_file(&dir, "u.dtd", "<!ENTITY g \"a%nope;b\">");
    let (_, dtd) = parse_at_ok("<!DOCTYPE a SYSTEM \"u.dtd\"><a/>", dir_str);
    assert!(matches!(&dtd.entities["g"], EntityDecl::InternalGeneral(v) if v == "ab"));
    assert!(dtd.has_perefs);
}

#[test]
fn entity_value_syntax_precheck() {
    let dir = scratch("ev_syntax");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // The pre-check (:3822-3850): every % and every non-charref & must be
    // a well-formed Name ';' — a malformed one is fatal even in an
    // external subset (probe v1: "%b" without the ';' is fatal).
    write_file(&dir, "s1.dtd", "<!ENTITY g \"a%b\">");
    parse_at_err("<!DOCTYPE a SYSTEM \"s1.dtd\"><a/>", dir_str);
    // A bare % and a malformed & reference are fatal too.
    write_file(&dir, "s2.dtd", "<!ENTITY g \"a% b\">");
    parse_at_err("<!DOCTYPE a SYSTEM \"s2.dtd\"><a/>", dir_str);
    write_file(&dir, "s3.dtd", "<!ENTITY g \"a&b\">");
    parse_at_err("<!DOCTYPE a SYSTEM \"s3.dtd\"><a/>", dir_str);
    // EOF right after the opening quote: the first pass stops there.
    write_file(&dir, "s4.dtd", "<!ENTITY g \"open");
    parse_at_err("<!DOCTYPE a SYSTEM \"s4.dtd\"><a/>", dir_str);
}

#[test]
fn entity_value_pe_inside_spliced_content_expands() {
    let dir = scratch("ev_spliced");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // probe in11: a declaration inside spliced external PE content has
    // inputNr > 1, so its value's %pe; expands instead of PE_INTERNAL.
    write_file(&dir, "sp.ent", "<!ENTITY % q 'v'><!ENTITY % r '%q;'>");
    let (_, dtd) = parse_at_ok(
        "<!DOCTYPE a [<!ENTITY % pe SYSTEM \"sp.ent\">%pe;]><a/>",
        dir_str,
    );
    assert!(matches!(&dtd.parameters["r"], EntityDecl::InternalParameter(v) if v == "v"));
}

#[test]
fn entity_value_external_pe_load_rules() {
    let dir = scratch("ev_load");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // probe in14: a failed open inside xmlLoadEntityContent is FATAL
    // (2.11.9 parser.c:8094-8098) — NOENT is always on for xsltproc
    // (XSLT_PARSE_OPTIONS), so the load is always attempted.
    write_file(
        &dir,
        "lf.dtd",
        "<!ENTITY % miss SYSTEM \"no_such_xyz.ent\"><!ENTITY g \"%miss;\">",
    );
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"lf.dtd\"><a/>", dir_str);
    assert!(m.contains("INTERNAL_ERROR"), "{m}");
    // `%u;` never names a general entity, which has a table of its own.
    write_file(&dir, "np.ent", "x");
    write_file(
        &dir,
        "up.dtd",
        "<!ENTITY u SYSTEM \"np.ent\" NDATA png><!ENTITY g \"%u;\">",
    );
    let (_, dtd) = parse_at_ok("<!DOCTYPE a SYSTEM \"up.dtd\"><a/>", dir_str);
    assert!(matches!(&dtd.entities["g"], EntityDecl::InternalGeneral(v) if v.is_empty()));
}

#[test]
fn entity_value_pe_load_rejects_non_char() {
    let dir = scratch("ev_ctlchar");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // probe in18: xmlLoadEntityContent's IS_CHAR loop (:8113-8132) fatals
    // on any non-IS_CHAR character in the loaded file.
    write_file(
        &dir,
        "cc.dtd",
        "<!ENTITY % p SYSTEM \"cc.ent\"><!ENTITY g \"%p;\">",
    );
    std::fs::write(dir.join("cc.ent"), b"a\x01b").unwrap();
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"cc.dtd\"><a/>", dir_str);
    assert!(m.contains("INVALID_CHAR"), "{m}");
    // The same file WITHOUT the control char loads and expands.
    std::fs::write(dir.join("cc.ent"), b"ab").unwrap();
    let (_, dtd) = parse_at_ok("<!DOCTYPE a SYSTEM \"cc.dtd\"><a/>", dir_str);
    assert!(matches!(&dtd.entities["g"], EntityDecl::InternalGeneral(v) if v == "ab"));
}

#[test]
fn external_pe_loads_and_splices() {
    let dir = scratch("ext_pe");
    // The base is a document FILE URI (xmlResolvePath strips the last
    // segment — uri.c:1911-1913), not a bare directory.
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    write_file(&dir, "pe.ent", "<!ATTLIST a x CDATA \"pe\">");
    let (doc, dtd) = parse_at_ok(
        "<!DOCTYPE a [<!ENTITY % pe SYSTEM \"pe.ent\">%pe;]><a/>",
        dir_str,
    );
    assert!(dtd.has_perefs);
    let a = root_element(&doc);
    assert_eq!(
        doc.get(doc.attribute(a, "x").unwrap()).value.as_deref(),
        Some("pe")
    );
    // A PEReference inside the external subset splices like anywhere else.
    write_file(&dir, "inner.ent", "<!ATTLIST a y CDATA \"in\">");
    write_file(&dir, "t.dtd", "<!ENTITY % pe SYSTEM \"inner.ent\">%pe;");
    let (doc, _) = parse_at_ok("<!DOCTYPE a SYSTEM \"t.dtd\"><a/>", dir_str);
    let a = root_element(&doc);
    assert_eq!(
        doc.get(doc.attribute(a, "y").unwrap()).value.as_deref(),
        Some("in")
    );
}

#[test]
fn external_pe_missing_expands_to_nothing() {
    let dir = scratch("ext_pe_missing");
    // The base is a document FILE URI (xmlResolvePath strips the last
    // segment — uri.c:1911-1913), not a bare directory.
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // Unreadable external PE: a warning, and the reference doesn't count (parser.c:7994).
    let (doc, dtd) = parse_at_ok(
        "<!DOCTYPE a [<!ENTITY % pe SYSTEM \"nope.ent\">%pe;]><a/>",
        dir_str,
    );
    assert!(!dtd.has_perefs);
    assert_eq!(doc.children(doc.root()).len(), 1);
}

#[test]
fn external_pe_text_decl_and_loop_guard() {
    let dir = scratch("ext_pe_td");
    // The base is a document FILE URI (xmlResolvePath strips the last
    // segment — uri.c:1911-1913), not a bare directory.
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // An external PE may carry a TextDecl at its very start (2.11.9
    // parser.c:8045-8048) — and it must carry encoding= (MISSING_ENCODING,
    // probed): '<?xml ?>' is fatal here too.
    write_file(&dir, "td0.ent", "<?xml ?>\n<!ATTLIST a x CDATA \"t\">");
    let m = parse_at_err(
        "<!DOCTYPE a [<!ENTITY % pe SYSTEM \"td0.ent\">%pe;]><a/>",
        dir_str,
    );
    assert!(m.contains("MISSING_ENCODING"), "{m}");
    write_file(
        &dir,
        "td.ent",
        "<?xml encoding=\"UTF-8\"?>\n<!ATTLIST a x CDATA \"t\">",
    );
    let (doc, _) = parse_at_ok(
        "<!DOCTYPE a [<!ENTITY % pe SYSTEM \"td.ent\">%pe;]><a/>",
        dir_str,
    );
    let a = root_element(&doc);
    assert_eq!(
        doc.get(doc.attribute(a, "x").unwrap()).value.as_deref(),
        Some("t")
    );
    // A self-referencing external PE is ENTITY_LOOP (parser.c:7685).
    write_file(&dir, "loop.ent", "%loop;");
    let m = parse_at_err(
        "<!DOCTYPE a [<!ENTITY % loop SYSTEM \"loop.ent\">%loop;]><a/>",
        dir_str,
    );
    assert!(m.contains("ENTITY_LOOP"), "{m}");
}

#[test]
fn undeclared_peref_fatal_without_external_subset() {
    // 2.11.9 sets hasPErefs at the END of xmlParsePEReference (parser.c:
    // 8052), AFTER the undeclared check (:7946): the FIRST undeclared %pe;
    // in a document with no external subset sees hasPErefs=0 → FATAL
    // "PEReference: %x; not found" (probed).
    dtd_err("<!DOCTYPE a [%missing;]><a/>");
    // standalone='yes' fatals regardless of the subset (probed).
    dtd_err("<?xml version=\"1.0\" standalone=\"yes\"?><!DOCTYPE a [%missing;]><a/>");
    dtd_err(
        "<?xml version=\"1.0\" standalone=\"yes\"?><!DOCTYPE a SYSTEM \"sub.dtd\" [%missing;]><a/>",
    );
    // Tolerated with an external subset: the SYSTEM id sets has_external_subset
    // in parse_doctype BEFORE the subset is parsed (2.11.9 parser.c:8303),
    // and a missing subset file is itself only a warning (probed).
    let (_, dtd) = parse_dtd("<!DOCTYPE a SYSTEM \"nope_m03h.dtd\" [%missing;]><a/>");
    assert!(dtd.has_perefs);
    // A declared general entity is not a parameter entity (xmlGetParameterEntity
    // only searches the parameter tables, entities.c:428) → same handling:
    // fatal under standalone (probed) and fatal without it too (no subset,
    // hasPErefs=0 — probe 10 ).
    dtd_err("<?xml version=\"1.0\" standalone=\"yes\"?><!DOCTYPE a [<!ENTITY g \"v\">%g;]><a/>");
    dtd_err("<!DOCTYPE a [<!ENTITY g \"v\">%g;]><a/>");
}

#[test]
fn entity_declarations_are_first_wins() {
    // xmlAddEntity refuses redeclarations (entities.c:269-279, the
    // XML_WAR_ENTITY_REDEFINED warning at SAX2.c:540 is non-fatal).
    let (_, dtd) = parse_dtd("<!DOCTYPE a [<!ENTITY e \"first\"><!ENTITY e \"second\">]><a/>");
    assert!(matches!(&dtd.entities["e"], EntityDecl::InternalGeneral(v) if v == "first"));
    // Internal declarations win over external ones (the tables are
    // consulted internal-first, entities.c:208/428).
    let dir = scratch("ext_first");
    // The base is a document FILE URI (xmlResolvePath strips the last
    // segment — uri.c:1911-1913), not a bare directory.
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    write_file(&dir, "t.dtd", "<!ENTITY e \"external\">");
    let (_, dtd) = parse_at_ok(
        "<!DOCTYPE a SYSTEM \"t.dtd\" [<!ENTITY e \"internal\">]><a/>",
        dir_str,
    );
    assert!(matches!(
        &dtd.entities["e"],
        EntityDecl::InternalGeneral(v) if v == "internal"
    ));
}

#[test]
fn pe_nesting_depth_limit() {
    // The same 39/99 pair as the general-entity road: libxml2 2.11.9 parses 39 stacked parameter
    // entities and rejects the 40th (probed: 99 parse under `--huge`, the 100th fails).
    let dir = scratch("pe_depth");
    // The base is a document FILE URI (xmlResolvePath strips the last
    // segment — uri.c:1911-1913), not a bare directory.
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // Accepted chain: q0..q38 — 39 live frames at the deepest point.
    // (Rust's format! is not printf: '%' is an ordinary character.)
    for i in 0..38 {
        write_file(
            &dir,
            &format!("q{i}.ent"),
            &format!(
                "<!ENTITY % q{} SYSTEM \"q{}.ent\">%q{};",
                i + 1,
                i + 1,
                i + 1
            ),
        );
    }
    write_file(&dir, "q38.ent", "<!ELEMENT a EMPTY>");
    parse_at_ok(
        "<!DOCTYPE a [<!ENTITY % q0 SYSTEM \"q0.ent\">%q0;]><a/>",
        dir_str,
    );
    // Fatal chain: r0..r39 each reference the next — r39's reference would
    // push the 40th frame (r40.ent exists so the load succeeds first).
    for i in 0..40 {
        write_file(
            &dir,
            &format!("r{i}.ent"),
            &format!(
                "<!ENTITY % r{} SYSTEM \"r{}.ent\">%r{};",
                i + 1,
                i + 1,
                i + 1
            ),
        );
    }
    write_file(&dir, "r40.ent", "");
    let m = parse_at_err(
        "<!DOCTYPE a [<!ENTITY % r0 SYSTEM \"r0.ent\">%r0;]><a/>",
        dir_str,
    );
    assert!(m.contains("Maximum entity nesting depth exceeded"), "{m}");
    // Under XML_PARSE_HUGE the pair moves to 99/100: the r-chain parses.
    let huge = ParseOptions {
        huge: true,
        ..XSLT_PARSE_OPTIONS
    };
    assert!(
        parse_at(
            "<!DOCTYPE a [<!ENTITY % r0 SYSTEM \"r0.ent\">%r0;]><a/>".as_bytes(),
            Some(dir_str),
            huge
        )
        .is_ok()
    );
}

// -- Entity expansion in content (NOENT) -------------------------

#[test]
fn entity_content_nested_internal() {
    // general/bug-139: `<!ENTITY bar "&foo; BAR">` expands recursively.
    let doc = ok(
        "<!DOCTYPE section [\n<!ENTITY foo \"FOO\">\n<!ENTITY bar \"&foo; BAR\">\n]>\n\
             <section>My title is &bar; and some.</section>",
    );
    let s = root_element(&doc);
    assert_eq!(doc.string_value(s), "My title is FOO BAR and some.");
    // ONE merged text node: the replacement text is spliced into the input
    // and parsed in place, so push_text coalesces it with the surrounding
    // text — exactly what libxml2 gets by routing the entity's first/last
    // text child through sax->characters (parser.c:7290-7330).
    assert_eq!(doc.children(s).len(), 1);
}

#[test]
fn entity_content_markup_builds_nodes() {
    let doc = ok("<!DOCTYPE r [\n<!ENTITY e \"<a>text</a>\">\n]>\n<r>pre&e;post</r>");
    let r = root_element(&doc);
    let kids = doc.children(r);
    assert_eq!(kids.len(), 3);
    assert_eq!(doc.get(kids[0]).kind, NodeKind::Text);
    assert_eq!(doc.string_value(kids[0]), "pre");
    assert_eq!(doc.get(kids[1]).kind, NodeKind::Element);
    assert_eq!(doc.get(kids[1]).name, "a");
    assert_eq!(doc.string_value(kids[1]), "text");
    assert_eq!(doc.get(kids[2]).kind, NodeKind::Text);
    assert_eq!(doc.string_value(kids[2]), "post");
}

#[test]
fn entity_content_text_coalesces_both_ways() {
    // The splice sits between two literal runs: both merge into one node.
    let doc = ok("<!DOCTYPE r [\n<!ENTITY e \"pre\">\n]>\n<r>&e;post</r>");
    let r = root_element(&doc);
    assert_eq!(doc.children(r).len(), 1);
    assert_eq!(doc.string_value(r), "prepost");
    let doc = ok("<!DOCTYPE r [\n<!ENTITY e \"post\">\n]>\n<r>pre&e;</r>");
    let r = root_element(&doc);
    assert_eq!(doc.children(r).len(), 1);
    assert_eq!(doc.string_value(r), "prepost");
}

#[test]
fn entity_content_charref_value() {
    // general/bug-24-: `<!ENTITY mdash "&#x2014;">` — the charref is
    // expanded at DECLARATION time, so the spliced text is the character.
    let doc = ok(
        "<!DOCTYPE article [\n<!ENTITY mdash \"&#x2014;\">\n<!ENTITY hellip \"&#x2026;\">\n]>\n\
             <article>a&mdash;b&hellip;c</article>",
    );
    let a = root_element(&doc);
    assert_eq!(doc.string_value(a), "a\u{2014}b\u{2026}c");
    assert_eq!(doc.children(a).len(), 1);
}

#[test]
fn entity_content_undeclared_rule() {
    // The WFC rule (2.11.9 parser.c:7596-7611, xmlParseEntityRef — probed
    // with the real judge): FATAL iff standalone='yes' or the
    // document has neither an external subset nor a completed PE ref.
    // No escape here → fatal.
    err("<!DOCTYPE r [\n<!ENTITY foo \"FOO\">\n]>\n<r>&bar;</r>");
    // ... but with a completed PE ref present the reference is TOLERATED
    // and contributes nothing (probe pe-empty.xml: rc 0, `<r/>`).
    let doc =
        ok("<!DOCTYPE r [\n<!ENTITY % pe \"\">\n%pe;\n<!ENTITY foo \"FOO\">\n]>\n<r>x&bar;y</r>");
    assert_eq!(doc.string_value(root_element(&doc)), "xy");
}

#[test]
fn entity_undeclared_attribute_tolerated_with_external_subset() {
    // An undeclared entity in a START-TAG attribute
    // value is TOLERATED when an external subset is declared — even a
    // MISSING one (has_external_subset is set before the load; the failed
    // open is only a warning, D5). The reference contributes nothing, so
    // the attribute value is empty.
    let doc = ok("<!DOCTYPE a SYSTEM \"nonexistent.dtd\"><a x=\"&foo;\">t</a>");
    let a = root_element(&doc);
    assert_eq!(
        doc.get(doc.attribute(a, "x").unwrap()).value.as_deref(),
        Some("")
    );
    // ... but standalone="yes" still fatals.
    err(
        "<?xml version=\"1.0\" standalone=\"yes\"?><!DOCTYPE a SYSTEM \"nonexistent.dtd\"><a x=\"&foo;\">t</a>",
    );
}

#[test]
fn undeclared_general_in_entity_content_always_fatal() {
    // Entity content is parsed in a CHILD
    // context whose standalone/hasExternalSubset/hasPErefs are fresh, so
    // an undeclared reference there is fatal in EVERY configuration —
    // even when the parent document declares a subset or a PE ref.
    err("<!DOCTYPE r SYSTEM \"nonexistent.dtd\" [<!ENTITY e \"&bar;\">]><r>&e;</r>");
    err("<!DOCTYPE r [<!ENTITY % pe \"\"> %pe; <!ENTITY e \"&bar;\">]><r>&e;</r>");
    // ... and in an attribute inside entity content (p12).
    err("<!DOCTYPE r SYSTEM \"nonexistent.dtd\" [<!ENTITY e \"<a x='&bar;'/>\">]><r>&e;</r>");
}

#[test]
fn undeclared_general_content_entity_ref_node() {
    // A TOLERATED undeclared general-entity CONTENT reference adds
    // an XML_ENTITY_REF_NODE to the current element (xmlParseReference →
    // sax->reference → xmlSAX2Reference, SAX2.c:2499) — a leaf whose `name`
    // is the entity name and whose `value` is None. It is invisible to
    // string-value (value-of never sees it) but present in the tree: the
    // serializer prints `&e;` and xsl:copy-of copies it.
    let doc = ok("<!DOCTYPE r SYSTEM \"nonexistent.dtd\"><r>&e;</r>");
    let r = root_element(&doc);
    let kids = doc.children(r);
    assert_eq!(kids.len(), 1);
    assert_eq!(doc.get(kids[0]).kind, NodeKind::EntityRef);
    assert_eq!(doc.get(kids[0]).name, "e");
    assert!(doc.get(kids[0]).value.is_none());
    assert_eq!(doc.string_value(r), "");
    // A reference between text stays a SEPARATE node — the two text runs do
    // not coalesce across the entity reference (push_text only merges with a
    // trailing Text sibling).
    let doc = ok("<!DOCTYPE r SYSTEM \"nonexistent.dtd\"><r>a&e;b</r>");
    let r = root_element(&doc);
    let kids = doc.children(r);
    assert_eq!(kids.len(), 3);
    assert_eq!(doc.get(kids[0]).kind, NodeKind::Text);
    assert_eq!(doc.get(kids[0]).value.as_deref(), Some("a"));
    assert_eq!(doc.get(kids[1]).kind, NodeKind::EntityRef);
    assert_eq!(doc.get(kids[1]).name, "e");
    assert_eq!(doc.get(kids[2]).kind, NodeKind::Text);
    assert_eq!(doc.get(kids[2]).value.as_deref(), Some("b"));
    assert_eq!(doc.string_value(r), "ab");
}

#[test]
fn entity_nesting_depth_limit() {
    // The 40th stacked entity input is RESOURCE_LIMIT and the 39th parses (probed: 39
    // general-entity splices in content parse, 40 fail). e0..e(K-1) chain into eK = "x", so `&e0;`
    // splices K frames.
    let chain = |k: usize| {
        let mut decls = String::new();
        for i in 0..k {
            decls.push_str(&format!("<!ENTITY e{i} \"&e{};\">", i + 1));
        }
        decls.push_str(&format!("<!ENTITY e{k} \"x\">"));
        format!("<!DOCTYPE r [\n{decls}\n]>\n<r>&e0;</r>")
    };
    assert!(parse_at(chain(39).as_bytes(), None, XSLT_PARSE_OPTIONS).is_ok());
    let m = parse_at_err(&chain(40), ".");
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
    // The same pair under XML_PARSE_HUGE: 99 parse, the 100th fails.
    let huge = ParseOptions {
        huge: true,
        ..XSLT_PARSE_OPTIONS
    };
    assert!(parse_at(chain(99).as_bytes(), None, huge).is_ok());
    assert!(parse_at(chain(100).as_bytes(), None, huge).is_err());
}

#[test]
fn entity_external_general_from_disk() {
    // general/bug-110: an external parsed entity contributes real markup,
    // and the oracle (libxml2 2.11.9) REGISTERS its ID.
    let dir = scratch("ent_gen");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    write_file(&dir, "t.ent", "<elem id=\"id0\"/>");
    // The general/bug-110 shape: whitespace, the reference, then a comment —
    // the spliced element must not swallow the rest of the content.
    let (doc, _dtd) = parse_at_ok(
        "<!DOCTYPE root [\n<!ATTLIST elem id ID #IMPLIED>\n\
             <!ENTITY target SYSTEM \"t.ent\">\n]>\n\
             <root> \n  &target;\n  <!-- <elem id='id0' /> --> \n</root>",
        dir_str,
    );
    let r = root_element(&doc);
    let kids = doc.children(r);
    // text, elem, text, comment, text — document order.
    assert_eq!(kids.len(), 5);
    assert_eq!(doc.get(kids[1]).kind, NodeKind::Element);
    assert_eq!(doc.get(kids[1]).name, "elem");
    assert_eq!(doc.get(kids[3]).kind, NodeKind::Comment);
    assert!(
        id_attr(&doc, "id0").is_some(),
        "id from entity content not registered"
    );
}

#[test]
fn entity_external_missing_expands_to_nothing() {
    // A failed open is a libxml2 WARNING when not validating (D5): the
    // reference expands to nothing and the document stays well-formed.
    let dir = scratch("ent_missing");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    let (doc, _dtd) = parse_at_ok(
        "<!DOCTYPE r [\n<!ENTITY e SYSTEM \"nope.ent\">\n]>\n<r>x&e;y</r>",
        dir_str,
    );
    let r = root_element(&doc);
    assert_eq!(doc.string_value(r), "xy");
    assert_eq!(doc.children(r).len(), 1);
}

#[test]
fn entity_external_nested_reference() {
    // An external entity's content may itself reference internal entities.
    let dir = scratch("ent_nested");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    write_file(&dir, "t.ent", "[&inner;]");
    let (doc, _dtd) = parse_at_ok(
        "<!DOCTYPE r [\n<!ENTITY inner \"IN\">\n<!ENTITY e SYSTEM \"t.ent\">\n]>\n<r>&e;</r>",
        dir_str,
    );
    let r = root_element(&doc);
    assert_eq!(doc.string_value(r), "[IN]");
}

#[test]
fn entity_text_decl_requires_encoding() {
    // An external general entity's TextDecl (parsed via the pseudoroot
    // path, 2.11.9 parser.c:12722-12732) must carry encoding= —
    // MISSING_ENCODING otherwise (probed). With it, the decl is consumed
    // and the rest of the entity is ordinary content.
    let dir = scratch("ent_td");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    write_file(&dir, "noenc.ent", "<?xml ?>hello");
    let m = parse_at_err(
        "<!DOCTYPE r [\n<!ENTITY e SYSTEM \"noenc.ent\">\n]>\n<r>&e;</r>",
        dir_str,
    );
    assert!(m.contains("MISSING_ENCODING"), "{m}");
    // Version present without a blank before '?>' → SPACE_REQUIRED.
    write_file(&dir, "nover.ent", "<?xml version=\"1.0\"?>hello");
    let m = parse_at_err(
        "<!DOCTYPE r [\n<!ENTITY e SYSTEM \"nover.ent\">\n]>\n<r>&e;</r>",
        dir_str,
    );
    assert!(m.contains("SPACE_REQUIRED"), "{m}");
    write_file(
        &dir,
        "enc.ent",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>hello",
    );
    let (doc, _dtd) = parse_at_ok(
        "<!DOCTYPE r [\n<!ENTITY e SYSTEM \"enc.ent\">\n]>\n<r>&e;</r>",
        dir_str,
    );
    let r = root_element(&doc);
    assert_eq!(doc.string_value(r), "hello");
    // Encoding without the version is fine too (version is optional).
    write_file(&dir, "enc2.ent", "<?xml encoding=\"UTF-8\"?>hello");
    let (doc, _dtd) = parse_at_ok(
        "<!DOCTYPE r [\n<!ENTITY e SYSTEM \"enc2.ent\">\n]>\n<r>&e;</r>",
        dir_str,
    );
    let r = root_element(&doc);
    assert_eq!(doc.string_value(r), "hello");
}

#[test]
fn entity_text_decl_version_mismatch() {
    // 2.11.9 parser.c:12727-12731 (probed): a document whose version is
    // "1.0" cannot reference an external general entity whose TextDecl
    // declares another version. The document version DEFAULTS to "1.0"
    // when there is no declaration (xmlParseDocument:10758) — a
    // declaration-less document still fails (the task text's
    // "NULL when no decl → check skipped" was wrong).
    let dir = scratch("ent_vmm");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    write_file(
        &dir,
        "v11.ent",
        "<?xml version=\"1.1\" encoding=\"UTF-8\"?>hello",
    );
    write_file(
        &dir,
        "v10.ent",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>hello",
    );
    write_file(&dir, "nover.ent", "<?xml encoding=\"UTF-8\"?>hello");
    write_file(
        &dir,
        "badver.ent",
        "<?xml version=\"1\" encoding=\"UTF-8\"?>hello",
    );

    // Document declares 1.0: mismatch fatal, matching version not.
    let m = parse_at_err(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE r [\n<!ENTITY e SYSTEM \"v11.ent\">\n]>\n<r>&e;</r>",
        dir_str,
    );
    assert!(m.contains("VERSION_MISMATCH"), "{m}");
    let (doc, _dtd) = parse_at_ok(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE r [\n<!ENTITY e SYSTEM \"v10.ent\">\n]>\n<r>&e;</r>",
        dir_str,
    );
    assert_eq!(doc.string_value(root_element(&doc)), "hello");
    // No version attribute → default "1.0" → passes.
    let (doc, _dtd) = parse_at_ok(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE r [\n<!ENTITY e SYSTEM \"nover.ent\">\n]>\n<r>&e;</r>",
        dir_str,
    );
    assert_eq!(doc.string_value(root_element(&doc)), "hello");
    // Malformed VersionNum (no '.') → silently the default "1.0" too
    // (xmlParseVersionNum returns NULL without an error, probed).
    let (doc, _dtd) = parse_at_ok(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE r [\n<!ENTITY e SYSTEM \"badver.ent\">\n]>\n<r>&e;</r>",
        dir_str,
    );
    assert_eq!(doc.string_value(root_element(&doc)), "hello");

    // NO declaration: the default version is still "1.0" → mismatch fatal.
    let m = parse_at_err(
        "<!DOCTYPE r [\n<!ENTITY e SYSTEM \"v11.ent\">\n]>\n<r>&e;</r>",
        dir_str,
    );
    assert!(m.contains("VERSION_MISMATCH"), "{m}");

    // Document version 1.1 → the check is skipped entirely.
    let (doc, _dtd) = parse_at_ok(
        "<?xml version=\"1.1\"?>\n<!DOCTYPE r [\n<!ENTITY e SYSTEM \"v11.ent\">\n]>\n<r>&e;</r>",
        dir_str,
    );
    assert_eq!(doc.string_value(root_element(&doc)), "hello");
}

#[test]
fn entity_text_decl_version_mismatch_nested_skipped() {
    // The check reads oldctxt->version (2.11.9 parser.c:12727) — the entity
    // context (xmlCreateEntityParserCtxtInternal) and the balanced-chunk
    // context (xmlCreateMemoryParserCtxt) both carry version NULL, so a
    // reference from INSIDE an entity expansion skips it (probed: both
    // nested cases OK under a "1.0" document).
    let dir = scratch("ent_vmm_nest");
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    write_file(
        &dir,
        "v11.ent",
        "<?xml version=\"1.1\" encoding=\"UTF-8\"?>hello",
    );
    // External entity a's content references external entity b (TD 1.1).
    write_file(&dir, "a.ent", "&b;");
    let (doc, _dtd) = parse_at_ok(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE r [\n<!ENTITY a SYSTEM \"a.ent\">\n<!ENTITY b SYSTEM \"v11.ent\">\n]>\n<r>&a;</r>",
        dir_str,
    );
    assert_eq!(doc.string_value(root_element(&doc)), "hello");
    // An INTERNAL entity's value references the external entity too: the
    // balanced chunk parses in a fresh context (version NULL) → skipped.
    let (doc, _dtd) = parse_at_ok(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE r [\n<!ENTITY a \"&b;\"><!ENTITY b SYSTEM \"v11.ent\">\n]>\n<r>&a;</r>",
        dir_str,
    );
    assert_eq!(doc.string_value(root_element(&doc)), "hello");
}

#[test]
fn entity_in_start_tag_attribute() {
    // general/bug-140: `xmlns="&svgns;"` in a stylesheet start tag.
    let doc = ok(
        "<!DOCTYPE r [\n<!ENTITY svgns \"http://www.w3.org/2000/svg\">\n]>\n\
             <r xmlns=\"&svgns;\"/>",
    );
    let r = root_element(&doc);
    assert_eq!(
        doc.resolve_namespace(r, ""),
        Some("http://www.w3.org/2000/svg")
    );
    // Nested references and plain attributes expand the same way:
    // a = "X", b = "&a;Y", c = "&b;Z".
    let doc = ok(
        "<!DOCTYPE r [\n<!ENTITY a \"X\"><!ENTITY b \"&a;Y\"><!ENTITY c \"&b;Z\">\n]>\n\
             <r k=\"&c;\" j=\"&a;\"/>",
    );
    let r = root_element(&doc);
    assert_eq!(
        doc.get(doc.attribute(r, "k").unwrap()).value.as_deref(),
        Some("XYZ")
    );
    assert_eq!(
        doc.get(doc.attribute(r, "j").unwrap()).value.as_deref(),
        Some("X")
    );
}

#[test]
fn entity_amplification_guard() {
    // XML_PARSER_ALLOWED_EXPANSION (1e6) with maxAmpl 5: a 20000-char
    // entity referenced 50 times expands past the cap while the consumed
    // ORIGINAL input stays tiny → RESOURCE_LIMIT.
    let value = "x".repeat(20_000);
    let refs = "&e;".repeat(50);
    let m = parse_at_err(
        &format!("<!DOCTYPE r [\n<!ENTITY e \"{value}\">\n]>\n<r>{refs}</r>"),
        ".",
    );
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
}

#[test]
fn entity_amplification_big_literal_in_big_document_passes() {
    // The document-level denominator is the ORIGINAL characters walked past, measured BEFORE this
    // splice's content is added to `spliced` (the spliced content has not been walked past yet): a
    // 512 KB literal referenced twice charges 1 024 040 (> 1 000 000) against ~512 KB of original
    // document — ratio 204 808 < consumed, so it parses. Judge: our probes (a big literal in a
    // document at least 5x its size passes); before the fix the denominator was ~39 and the same
    // input was rejected.
    let value = "L".repeat(512_000);
    let doc = ok(&format!(
        "<!DOCTYPE r [\n<!ENTITY e \"{value}\">\n]>\n<r>&e;&e;</r>"
    ));
    let r = root_element(&doc);
    assert_eq!(doc.string_value(r).len(), 1_024_000);
}

#[test]
fn entity_amplification_nested_chain_fires_in_big_document() {
    // Inside an entity's content the check runs in libxml2's balanced-chunk memory context
    // (parser.c:12955), whose consumed is the entity's own raw-content offset — tiny — so a chain
    // whose expansion passes 1 000 000 is rejected even when the ORIGINAL document is 300 KB.
    // Judge: wide-15-1mb (the judge rejects a 1 MB document whose chain expands past the cap);
    // before the fix the document-wide denominator saved it.
    let mut decls = String::from("<!ENTITY z0 \"0123456789\">");
    for i in 1..=15 {
        decls.push_str(&format!("\n<!ENTITY z{i} \"&z{};&z{};\">", i - 1, i - 1));
    }
    let filler = "x".repeat(300_000);
    let m = parse_at_err(
        &format!("<!DOCTYPE r [\n{decls}\n]>\n<r>{filler}&z15;</r>"),
        ".",
    );
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
}

/// A doubling general-entity chain z0..zK: z0 is 10 chars, every z_i's RAW
/// value is `&z{i-1};&z{i-1};` (general references stay raw in values).
fn doubling_chain(k: usize) -> String {
    let mut decls = String::from("<!ENTITY z0 \"0123456789\">");
    for i in 1..=k {
        decls.push_str(&format!("\n<!ENTITY z{i} \"&z{};&z{};\">", i - 1, i - 1));
    }
    decls
}

#[test]
fn attribute_entity_amplification_chain_fires() {
    // parser.c:3981 (top-level) and :2677 (nested) charge ent->length + 20 per occurrence of a
    // declared general entity reference in an attribute value. A 15-level doubling chain charges
    // ~1.9M (> 1e6) against a tiny consumed document → the judge rejects it; before the charge our
    // side built the full 2^15 expansion and succeeded.
    let m = parse_at_err(
        &format!(
            "<!DOCTYPE r [\n{}\n]>\n<r attr=\"&z15;\"></r>",
            doubling_chain(15)
        ),
        ".",
    );
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
}

#[test]
fn attribute_entity_amplification_chain_below_cap_passes() {
    // The level below the cap: a 14-level chain charges ~950K (< 1e6) and parses, carrying the full
    // 2^14 × 10-char expansion (our probes attr-14 — the judge answers the same bytes).
    let (doc, _dtd) = parse_at_ok(
        &format!(
            "<!DOCTYPE r [\n{}\n]>\n<r attr=\"&z14;\"></r>",
            doubling_chain(14)
        ),
        ".",
    );
    let r = root_element(&doc);
    let a = doc.attribute(r, "attr").expect("attribute");
    assert_eq!(doc.get(a).value.as_deref().map(str::len), Some(163_840));
}

#[test]
fn attlist_default_entity_amplification_fires() {
    // An ATTLIST default's general entity reference is expanded at declaration through the same
    // xmlParseAttValueComplex charge (parser.c:3981). A 15-level chain fires; the judge rejects.
    let m = parse_at_err(
        &format!(
            "<!DOCTYPE r [\n{}\n<!ATTLIST r attr CDATA \"&z15;\">\n]>\n<r/>",
            doubling_chain(15)
        ),
        ".",
    );
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
}

#[test]
fn pe_value_entity_amplification_fires() {
    // parser.c:2744 charges ent->length + 20 per %pe; occurrence in an entity value. A 16-level
    // doubling PE chain in an external subset charges > 1e6 and the judge rejects; before the
    // charge our side built the full 2^16 stored value and succeeded. A top-level internal- subset
    // value may not hold a well-formed %pe; (ENTITY_PE_INTERNAL), so the chain lives in an external
    // DTD.
    let dir = scratch("pe_amp");
    let mut decls = String::from("<!ENTITY % p0 \"0123456789\">");
    for i in 1..=16 {
        decls.push_str(&format!("\n<!ENTITY % p{i} \"%p{};%p{};\">", i - 1, i - 1));
    }
    write_file(&dir, "pe.dtd", &decls);
    let base_str = dir.join("doc.xml").to_str().unwrap().to_string();
    let m = parse_at_err("<!DOCTYPE r SYSTEM \"pe.dtd\">\n<r/>", &base_str);
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
}

#[test]
fn pe_value_entity_amplification_below_cap_passes() {
    // The level below the cap: a 15-level PE chain charges ~656K (< 1e6) and the document parses.
    let dir = scratch("pe_amp_ok");
    let mut decls = String::from("<!ENTITY % p0 \"0123456789\">");
    for i in 1..=15 {
        decls.push_str(&format!("\n<!ENTITY % p{i} \"%p{};%p{};\">", i - 1, i - 1));
    }
    write_file(&dir, "pe.dtd", &decls);
    let base_str = dir.join("doc.xml").to_str().unwrap().to_string();
    let doc = parse_at_ok("<!DOCTYPE r SYSTEM \"pe.dtd\">\n<r/>", &base_str).0;
    assert_eq!(doc.string_value(root_element(&doc)), "");
}

#[test]
fn external_ge_two_refs_600k_passes() {
    // One 600 KB external entity referenced twice: the first splice folds the file's characters
    // into the denominator (parser.c:12818-12819), so the second reference's charge stays under
    // `consumed / 5` and the document parses with both copies (the judge answers rc 0 with
    // identical bytes).
    let dir = scratch("amp_ext_x2");
    write_file(&dir, "big.xml", &("L".repeat(614_400) + "\n"));
    let base_str = dir.join("doc.xml").to_str().unwrap().to_string();
    let doc = parse_at_ok(
        "<!DOCTYPE r [\n<!ENTITY big SYSTEM \"big.xml\">\n]>\n<r>&big;&big;</r>",
        &base_str,
    )
    .0;
    let r = root_element(&doc);
    assert_eq!(doc.string_value(r).len(), 1_228_802);
}

#[test]
fn external_ge_fold_up_keeps_the_attribute_chain_alive() {
    // b1 (external, small) holds "&b2;" and b2 is 600 KB: b2's characters fold into b1's frame at
    // the splice, and when b1's frame pops the fold reaches the document, so the later attribute
    // chain (charge ~2.0M) sees a 600K denominator and passes (the judge answers rc 0 with
    // identical bytes).
    let dir = scratch("amp_ext_foldup");
    write_file(&dir, "b2.xml", &("L".repeat(614_400) + "\n"));
    write_file(&dir, "b1.xml", "&b2;\n");
    let base_str = dir.join("doc.xml").to_str().unwrap().to_string();
    let (doc, _dtd) = parse_at_ok(
        &format!(
            "<!DOCTYPE r [\n<!ENTITY b2 SYSTEM \"b2.xml\">\n<!ENTITY b1 SYSTEM \"b1.xml\">\n{}\n]>\n<r>&b1;<f attr=\"&z15;\"></f></r>",
            doubling_chain(15)
        ),
        &base_str,
    );
    let r = root_element(&doc);
    let f = doc.children(r)[1];
    let a = doc.attribute(f, "attr").expect("attribute");
    assert_eq!(doc.get(a).value.as_deref().map(str::len), Some(327_680));
}

#[test]
fn external_ge_inside_internal_entity_does_not_fold_up() {
    // b1 is INTERNAL and holds "&big;" (external 600 KB). libxml2 folds the child's bytes into the
    // chunk context (parser.c:12818-12819), but the chunk tail folds only sizeentcopy back to the
    // document (parser.c:13086-13087), so the document denominator stays ~0 and the attribute chain
    // (~2.0M charge) fires (judge rc 6).
    let dir = scratch("amp_ext_nofoldup");
    write_file(&dir, "big.xml", &("L".repeat(614_400) + "\n"));
    let base_str = dir.join("doc.xml").to_str().unwrap().to_string();
    let m = parse_at_err(
        &format!(
            "<!DOCTYPE r [\n<!ENTITY big SYSTEM \"big.xml\">\n<!ENTITY b1 \"&big;\">\n{}\n]>\n<r>&b1;<f attr=\"&z15;\"></f></r>",
            doubling_chain(15)
        ),
        &base_str,
    );
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
}

#[test]
fn external_pe_double_ref_folds_once_but_charges_twice() {
    // %pe; twice: the judge folds the 600 KB comment PE into the denominator only on the FIRST
    // exhaustion (parser.c:2181-2184, XML_ENT_PARSED gate) but charges it at EVERY EOF (:2187). The
    // 16-level chain (~4.0M charge) pushes the numerator past 1e6 while the denominator stays ~600K
    // → RESOURCE_LIMIT; a double fold (1.2M denominator) would pass (judge rc 6).
    let dir = scratch("amp_pe_gate");
    write_file(
        &dir,
        "pe.xml",
        &("<!--".to_owned() + &"L".repeat(614_400) + "-->\n"),
    );
    let base_str = dir.join("doc.xml").to_str().unwrap().to_string();
    let m = parse_at_err(
        &format!(
            "<!DOCTYPE r [\n<!ENTITY % pe SYSTEM \"pe.xml\">\n%pe;\n%pe;\n{}\n]>\n<r attr=\"&z16;\"></r>",
            doubling_chain(16)
        ),
        &base_str,
    );
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
}

#[test]
fn external_ge_folds_only_on_first_parse() {
    // Six references to ONE 250 KB external entity: the numerator reaches ~1.5M, but the judge
    // folds the entity's bytes into the denominator only on its FIRST parse (parser.c:7221 sets
    // XML_ENT_PARSED; later references take :7351 with no fold, and the :7288 re-parse undoes the
    // fold at :7323), so the denominator stays ~256K and the sixth reference fires (judge rc 6;
    // per-occurrence folding kept the denominator at 1.5M and passed).
    let dir = scratch("amp_fold_once");
    write_file(&dir, "big.xml", &("L".repeat(256_000) + "\n"));
    let base_str = dir.join("doc.xml").to_str().unwrap().to_string();
    let m = parse_at_err(
        "<!DOCTYPE r [\n<!ENTITY big SYSTEM \"big.xml\">\n]>\n<r>&big;&big;&big;&big;&big;&big;</r>",
        &base_str,
    );
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
}

#[test]
fn external_pe_value_load_does_not_inflate_the_denominator() {
    // An entity VALUE holding "%extpe;" is walked at declaration time; the road that loads the
    // external value file (parser.c:2736 → xmlLoadEntityContent :8067) folds only `input->consumed`
    // (:8125), which stays 0 for a fresh file input (consumed only moves on buffer shrink), so the
    // 600 KB load does NOT inflate the denominator and the attribute chain (~2.0M charge) still
    // fires (both sides rc 6).
    let dir = scratch("amp_val_load");
    write_file(&dir, "val.xml", &("L".repeat(614_400) + "\n"));
    let ext_dtd = format!(
        "<!ENTITY % extpe SYSTEM \"val.xml\">\n<!ENTITY % p1 \"%extpe;\">\n{}\n",
        doubling_chain(15)
    );
    write_file(&dir, "ext.dtd", &ext_dtd);
    let base_str = dir.join("doc.xml").to_str().unwrap().to_string();
    let m = parse_at_err(
        "<!DOCTYPE r SYSTEM \"ext.dtd\">\n<r attr=\"&z15;\"></r>",
        &base_str,
    );
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
}

#[test]
fn entity_repeated_references_reexpand() {
    // libxml2 caches the parsed entity but grafts it again per reference;
    // splicing re-parses, which yields the same tree.
    let doc = ok("<!DOCTYPE r [\n<!ENTITY e \"ab\">\n]>\n<r>&e;&e;c</r>");
    let r = root_element(&doc);
    assert_eq!(doc.string_value(r), "ababc");
    assert_eq!(doc.children(r).len(), 1);
}

#[test]
fn external_pe_loads_without_dtdload() {
    // parser.c:7986-7991: an external PE is skipped only when NOENT,
    // DTDVALID, DTDLOAD, DTDATTR and replaceEntities are ALL absent —
    // with NOENT set (always, under XSLT_PARSE_OPTIONS) it loads even
    // without DTDLOAD.
    let dir = scratch("m03e_pe_noload");
    write_file(&dir, "pe.ent", "<!ENTITY e \"v\">");
    let base = dir.join("doc.xml");
    let base_str = base.to_str().unwrap().to_string();
    let off = ParseOptions {
        dtdload: false,
        ..XSLT_PARSE_OPTIONS
    };
    let doc = parse_at(
        "<!DOCTYPE a [<!ENTITY % pe SYSTEM \"pe.ent\"> %pe;]><a>&e;</a>".as_bytes(),
        Some(&base_str),
        off,
    )
    .unwrap();
    assert_eq!(doc.string_value(root_element(&doc)), "v");
}

#[test]
fn entity_spliced_content_carries_no_line() {
    // libxml2 parses a general
    // entity's replacement text in its OWN input context (parser.c:7197-7199
    // xmlParseBalancedChunkMemoryInternal), whose line is never
    // initialised, so every spliced node answers 0 (probe
    // `target/probe-m34c2x` case1/case4/case8: element, text and comment
    // inside `<!ENTITY ent "...">` all answer 0).
    let src = "<!DOCTYPE doc [\n<!ENTITY ent \"<e/>\">\n]>\n<doc>&ent;</doc>";
    let doc = ok(src);
    let d = root_element(&doc);
    let e = doc.children(d)[0];
    assert_eq!(doc.get(e).name, "e");
    assert_eq!(doc.get(e).line, 0, "spliced nodes carry no line in libxml2");
}

#[test]
fn entity_content_newlines_do_not_advance_the_document_line() {
    // The chunk context's line is a separate counter, so the
    // newlines INSIDE an internal entity's replacement text never advance
    // the document's line (probe case1: `<after/>` after a two-line entity
    // answers the document's running line, not running-line-plus-two).
    let src = "<!DOCTYPE doc [\n<!ENTITY ml \"<m/>\n<n/>\">\n]>\n<doc>&ml;<after/></doc>";
    let doc = ok(src);
    let d = root_element(&doc);
    let kids = doc.children(d);
    // The entity's own newline is a text node too (chunk context → 0).
    assert_eq!(kids.len(), 4);
    assert_eq!(doc.get(kids[0]).name, "m");
    assert_eq!(doc.get(kids[0]).line, 0);
    assert_eq!(doc.get(kids[1]).line, 0, "the entity's newline text node");
    assert_eq!(doc.get(kids[2]).name, "n");
    assert_eq!(doc.get(kids[2]).line, 0);
    assert_eq!(doc.get(kids[3]).name, "after");
    // Lines: 1 `<!DOCTYPE doc [`, 2-3 the ENTITY decl, 4 `]>`,
    // 5 `<doc>&ml;<after/></doc>` — the entity's own LF is skipped.
    assert_eq!(doc.get(kids[3]).line, 5);
}

#[test]
fn standalone_entity_text_carries_no_line() {
    // An entity reference whose text is NOT
    // adjacent to other text creates its own node in the chunk context → 0.
    // The task text's p2 claim (the reference's line) only holds when the
    // node MERGES into surrounding text — see the next test.
    let src = "<!DOCTYPE doc [\n<!ENTITY ent \"text\">\n]>\n<doc>&ent;</doc>";
    let doc = ok(src);
    let d = root_element(&doc);
    let kids = doc.children(d);
    assert_eq!(kids.len(), 1);
    assert_eq!(doc.get(kids[0]).line, 0);
}

#[test]
fn entity_text_merged_into_surrounding_text_keeps_its_stamp() {
    // The entity's text MERGES into
    // the preceding run (xmlSAX2Text coalescing) and keeps the stamp of the
    // run that created it — this is what the task text's p2 claim observed.
    let src = "<!DOCTYPE doc [\n<!ENTITY ent \"plain\">\n]>\n<doc>pre&ent;post</doc>";
    let doc = ok(src);
    let d = root_element(&doc);
    let kids = doc.children(d);
    assert_eq!(kids.len(), 1, "pre + plain + post coalesce");
    // `<doc>` sits on line 4; the merged node keeps that stamp.
    assert_eq!(doc.get(kids[0]).line, 4);
}

#[test]
fn entity_spliced_comment_pi_and_attribute_carry_no_line() {
    // Comments, PIs and attributes built
    // inside an internal entity all answer 0 — the attribute through its
    // parent fallback (xmlGetLineNoInternal, tree.c:4748) and the nodes
    // through the chunk context's uninitialised line.
    let src = "<!DOCTYPE doc [\n<!ENTITY ent \"<!--c--><?pi x?><e a='1'/>\">\n]>\n<doc>&ent;</doc>";
    let doc = ok(src);
    let d = root_element(&doc);
    let kids = doc.children(d);
    assert_eq!(kids.len(), 3);
    assert_eq!(doc.get(kids[0]).line, 0, "comment");
    assert_eq!(doc.get(kids[1]).line, 0, "PI");
    let e = kids[2];
    assert_eq!(doc.get(e).line, 0, "element");
    let a = doc.attribute(e, "a").expect("attribute a");
    assert_eq!(doc.get(a).line, 0, "attribute");
}

#[test]
fn literal_before_chain_does_not_inflate_the_chain_checks() {
    // Per-context numerator: the judge's chunk contexts restart their accumulation at each first
    // reference (parser.c:7186) and fold back at the chunk's end (:13086-13087), so a 900 KB
    // literal referenced BEFORE a doubling chain never inflates the chain's checks. Probed P5: the
    // judge answers rc 0 (out 3 522 603) on a 2.5 MB document + 900 KB literal + z12 chain — the
    // chain's frame accumulations stay under the cap (the deepest is ~237 K) and the document's
    // check after the fold has a 2.5 MB denominator. A single global accumulator fires inside the
    // chain. The input is over the gate's 1 MB file limit, so it cannot be a difftest case and is
    // pinned here instead.
    let value = "L".repeat(900 * 1024);
    let filler = "L".repeat(2500 * 1024);
    let doc = ok(&format!(
        "<!DOCTYPE r [\n{}\n<!ENTITY zlit \"{}\">\n]>\n<r><f>{filler}</f>&zlit;&z12;</r>",
        doubling_chain(12),
        value
    ));
    let r = root_element(&doc);
    assert_eq!(doc.string_value(r).len(), 2500 * 1024 + 900 * 1024 + 40_960);
}

#[test]
fn folded_chain_accumulation_fires_in_a_small_document() {
    // The fold-back pin: `&z13;&z14;` in a SMALL document (probed: judge rc 6). The z13 reference
    // folds ~475 K into the document's numerator; the z14 reference's chunk returns with ~950 K
    // folded back, so the document-level check (parser.c:7228) sees old + raw + child accumulator +
    // 20 ≈ 1.43M over a ~30-char denominator and fires. Without folding the frame's accumulator
    // back into the document's, the document stays at ~475 152 and we would answer rc 0 where the
    // judge fires. (A big LITERAL before the chain does NOT pin this: its own declaration inflates
    // the document offset — the denominator — so the judge's check passes; probed: the 900
    // KB-literal shape answers rc 0.)
    let m = parse_at_err(
        &format!(
            "<!DOCTYPE r [\n{}\n]>\n<r>&z13;&z14;</r>",
            doubling_chain(14)
        ),
        ".",
    );
    assert!(m.contains("RESOURCE_LIMIT"), "{m}");
}

/// Line ends and tabs in the text of an entity become spaces in an attribute, and lists lose the
/// spaces that an entity brings (parser.c:3996, 9164).
#[test]
fn entities_in_attributes_are_normalized() {
    let doc = ok(
        "<!DOCTYPE r [<!ENTITY e ' e&#9;&#38;#10;f '><!ATTLIST r n NMTOKENS #IMPLIED>]>\
         <r n=' &e; b' c='&e;b'/>",
    );
    let r = root_element(&doc);
    let value = |i: usize| doc.string_value(doc.attributes(r)[i]);
    assert_eq!([value(0), value(1)], ["e f b", " e  f b"]);
}

/// An empty CDATA section leaves a text behind that the text of an entity joins.
#[test]
fn the_text_of_an_entity_joins_an_empty_text() {
    let count = |content: &str| {
        let input = format!("<!DOCTYPE r [<!ENTITY t 'T<i/>'>]><r>{content}</r>");
        let doc = ok(&input);
        doc.children(root_element(&doc)).len()
    };
    assert_eq!([count("<![CDATA[]]>&t;"), count("&t;")], [2, 2]);
}
