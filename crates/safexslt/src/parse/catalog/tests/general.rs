//! Tests: general.

use super::*;

#[test]
fn normalize_public_matches_the_c_two_loops() {
    // Already normalized → None (:1047-1048).
    assert_eq!(normalize_public("a b"), None);
    assert_eq!(normalize_public("-//W3C//DTD XHTML 1.0//EN"), None);
    // Needs collapsing → the normalized string (:1050-1066).
    assert_eq!(normalize_public("a  b").as_deref(), Some("a b"));
    assert_eq!(normalize_public(" a").as_deref(), Some("a"));
    assert_eq!(normalize_public("a ").as_deref(), Some("a"));
    assert_eq!(normalize_public("a  ").as_deref(), Some("a"));
    assert_eq!(normalize_public("a b ").as_deref(), Some("a b"));
    assert_eq!(normalize_public("a\tb").as_deref(), Some("a b"));
    assert_eq!(normalize_public("a\n\nb").as_deref(), Some("a b"));
    // The EMPTY string normalizes to the EMPTY string (Some(""), the
    // callers turn that into a NULL name).
    assert_eq!(normalize_public(""), Some(String::new()));
}

#[test]
fn load_file_content_is_silent_and_nul_terminated() {
    let dir = scratch("content");
    let path = write(&dir, "f", "abc");
    let content = load_file_content(&path).unwrap();
    assert_eq!(&content[..4], b"abc\0");
    // A missing file and a DIRECTORY both answer None silently.
    assert!(load_file_content(&format!("{}/nope", dir_str(&dir))).is_none());
    assert!(load_file_content(&dir_str(&dir)).is_none());
}

#[test]
fn empty_public_id_is_dropped_but_an_empty_system_id_is_kept() {
    let dir = scratch("empty");
    // PUBLIC "" → normalize gives "" → name NULL → the hash add fails.
    let cat = write(&dir, "cat", "PUBLIC \"\" \"x.dtd\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert!(catal.sgml.is_empty());
    // SYSTEM "" keeps the EMPTY key (no normalization for SYSTEM).
    let cat = write(&dir, "cat2", "SYSTEM \"\" \"x.dtd\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    let entry = &catal.sgml[""];
    assert_eq!(entry.entry_type, CatalogEntryType::SgmlSystem);
}

#[test]
fn catalog_entries_recurse_and_a_missing_sub_catalog_is_ignored() {
    let dir = scratch("recurse");
    write(&dir, "cat2", "SYSTEM \"child\" \"c.dtd\"\n");
    let cat = write(
        &dir,
        "cat",
        "CATALOG \"cat2\"\nSYSTEM \"parent\" \"p.dtd\"\n",
    );
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.sgml.len(), 2);
    assert!(catal.sgml.contains_key("child"));
    assert!(catal.sgml.contains_key("parent"));
    // :2501 — a CATALOG whose file cannot be read fails SILENTLY.
    let cat = write(&dir, "cat3", "CATALOG \"nope\"\nSYSTEM \"p\" \"p.dtd\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.sgml.len(), 1);
}

#[test]
fn base_moves_the_base_for_later_uris() {
    let dir = scratch("base");
    // :2465-2468 — BASE takes the RAW argument (no buildURI).
    let cat = write(&dir, "cat", "BASE \"sub\"\nSYSTEM \"x\" \"y.dtd\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    // build_uri("y.dtd", "sub") — a base with no directory.
    assert_eq!(catal.sgml["x"].url.as_deref(), Some("y.dtd"));
}

#[test]
fn comments_are_skipped_and_an_unterminated_one_fails_the_load() {
    let dir = scratch("comment");
    let cat = write(&dir, "cat", "-- skip me --\nSYSTEM \"a\" \"b\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.sgml.len(), 1);
    // :2155-2157 — an unterminated comment answers NULL → -1.
    let cat = write(&dir, "cat2", "-- x");
    assert!(load_a_catalog(&cat).is_none());
}

#[test]
fn garbage_at_the_top_fails_and_blank_files_load_empty() {
    let dir = scratch("garbage");
    // The classifier skips digits (:2686-2689) but parse_name fails on
    // them → cur == NULL → -1.
    let cat = write(&dir, "cat", "123 SYSTEM \"a\" \"b\"\n");
    assert!(load_a_catalog(&cat).is_none());
    let cat = write(&dir, "cat2", "");
    let catal = load_a_catalog(&cat).unwrap();
    assert!(catal.sgml.is_empty());
    let cat = write(&dir, "cat3", "   \n  ");
    let catal = load_a_catalog(&cat).unwrap();
    assert!(catal.sgml.is_empty());
    // An EMBEDDED NUL stops the classification scan (:2686 `*first != 0`)
    // exactly like the end does: a leading NUL before '<' keeps the file
    // SGML, and the SGML parse then stops at the NUL → empty, SUCCESS.
    let cat = write(&dir, "cat4", "\0<catalog/>");
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.catalog_type, CatalogType::Sgml);
    assert!(catal.sgml.is_empty());
    assert!(catal.xml_entries.is_empty());
}

#[test]
fn a_missing_blank_after_the_keyword_stops_the_load_quietly() {
    let dir = scratch("nobland");
    // :2346-2350 — the break exits the WHILE: SUCCESS (true), no entry,
    // and nothing after it is parsed.
    let cat = write(&dir, "cat", "SYSTEM\"a\" \"b\"\nSYSTEM \"c\" \"d\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert!(catal.sgml.is_empty());
}

#[test]
fn an_unknown_keyword_with_a_quoted_argument_fails_the_whole_catalog() {
    let dir = scratch("unknown");
    // FOO is skipped whole (:2456 default), then `"a"` is parsed as a
    // keyword and fails the name scan → -1.
    let cat = write(&dir, "cat", "FOO \"a\" \"b\"\n");
    assert!(load_a_catalog(&cat).is_none());
    // A bare unknown keyword is simply skipped.
    let cat = write(&dir, "cat2", "FOO\nSYSTEM \"a\" \"b\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.sgml.len(), 1);
}

#[test]
fn duplicate_names_keep_the_first_entry() {
    let dir = scratch("dup");
    // xmlHashAddEntry refuses the duplicate (hash.c:597-600) → -1 → the
    // new entry is freed (:2480-2482).
    let cat = write(&dir, "cat", "SYSTEM \"k\" \"one\"\nSYSTEM \"k\" \"two\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.sgml.len(), 1);
    assert!(catal.sgml["k"].url.as_deref().unwrap().ends_with("one"));
}

#[test]
fn unquoted_pubids_need_a_trailing_blank() {
    let dir = scratch("unquoted");
    // At EOF IS_BLANK_CH(0) is false (:2212-2216) → -1.
    let cat = write(&dir, "cat", "SYSTEM foo bar");
    assert!(load_a_catalog(&cat).is_none());
    let cat = write(&dir, "cat2", "SYSTEM foo bar\n");
    let catal = load_a_catalog(&cat).unwrap();
    let expected = format!("{}/bar", dir_str(&dir));
    assert_eq!(catal.sgml["foo"].url.as_deref(), Some(expected.as_str()));
    // Single quotes work the same (:2183-2186).
    let cat = write(&dir, "cat3", "SYSTEM 'a' 'b'\n");
    let catal = load_a_catalog(&cat).unwrap();
    let expected = format!("{}/b", dir_str(&dir));
    assert_eq!(catal.sgml["a"].url.as_deref(), Some(expected.as_str()));
}

#[test]
fn entity_doctype_and_the_rest_are_checked_and_dropped() {
    let dir = scratch("dropped");
    // ENTITY/DOCTYPE/LINKTYPE/NOTATION parse name+pubid (:2392-2411) and
    // the trailing chain stores NOTHING for them.
    let cat = write(
        &dir,
        "cat",
        "ENTITY e \"f.ent\"\nDOCTYPE r \"x.dtd\"\nLINKTYPE l \"y\"\nNOTATION n \"z\"\n",
    );
    let catal = load_a_catalog(&cat).unwrap();
    assert!(catal.sgml.is_empty());
    // DELEGATE parses TWO pubids like PUBLIC (:2412-2445) but is dropped
    // by the trailing chain. (`DELEGATE PUBLIC "a" "b"` would leave "b"
    // unparsed and fail the name scan — the two-pubid form is the one
    // that loads.)
    let cat = write(&dir, "cat2", "DELEGATE \"-//foo//\" \"x\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert!(catal.sgml.is_empty());
    // :2389-2396 — the '%' is NOT consumed, so `ENTITY %pe "f"` fails the
    // name scan → -1.
    let cat = write(&dir, "cat3", "ENTITY %pe \"f\"\n");
    assert!(load_a_catalog(&cat).is_none());
    // SGMLDECL/DOCUMENT parse one pubid and are dropped.
    let cat = write(&dir, "cat4", "SGMLDECL \"d\"\nDOCUMENT \"doc\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert!(catal.sgml.is_empty());
}

#[test]
fn override_consumes_its_name_and_continues() {
    let dir = scratch("override");
    // :2374-2383 — OVERRIDE parses the second name and DROPS it.
    let cat = write(&dir, "cat", "OVERRIDE SYSTEM\nSYSTEM \"a\" \"b\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.sgml.len(), 1);
    // OVERRIDE with a garbage second name → -1.
    let cat = write(&dir, "cat2", "OVERRIDE 1\n");
    assert!(load_a_catalog(&cat).is_none());
}

#[test]
fn the_public_lookup_normalizes_and_the_system_lookup_does_not() {
    let dir = scratch("resolve-norm");
    let cat = write(
        &dir,
        "cat",
        "PUBLIC \"-//W3C//DTD  XHTML 1.0//EN\" \"x.dtd\"\nSYSTEM \"a  b\" \"y.dtd\"\n",
    );
    let catal = load_a_catalog(&cat).unwrap();
    let base = dir_str(&dir);
    let x = format!("{base}/x.dtd");
    let y = format!("{base}/y.dtd");
    // :2545-2547 — the lookup normalizes, so the RAW (doubled-space) id and
    // the normalized one both hit the entry the load side already normalized.
    assert_eq!(
        get_sgml_public(&catal, "-//W3C//DTD  XHTML 1.0//EN"),
        Some(x.as_str())
    );
    assert_eq!(
        get_sgml_public(&catal, "-//W3C//DTD XHTML 1.0//EN"),
        Some(x.as_str())
    );
    // :2581 — the SYSTEM lookup is a PLAIN xmlHashLookup: the doubled space
    // must be given exactly, and the collapsed form misses.
    assert_eq!(get_sgml_system(&catal, "a  b"), Some(y.as_str()));
    assert!(get_sgml_system(&catal, "a b").is_none());
}

#[test]
fn an_all_blank_public_id_resolves_to_nothing() {
    let dir = scratch("resolve-blank");
    // `SYSTEM ""` KEEPS the empty key (a-2-a), but the PUBLIC road must NOT
    // reach it: an EMPTY normalized id becomes a NULL key (:2547) and
    // `xmlHashLookup3` answers NULL for a NULL key (hash.c:828-829).
    let cat = write(
        &dir,
        "cat",
        "SYSTEM \"\" \"e.dtd\"\nPUBLIC \"-//f//\" \"p.dtd\"\n",
    );
    let catal = load_a_catalog(&cat).unwrap();
    let e = format!("{}/e.dtd", dir_str(&dir));
    assert_eq!(get_sgml_system(&catal, ""), Some(e.as_str()));
    assert!(get_sgml_public(&catal, "").is_none());
    assert!(get_sgml_public(&catal, "   ").is_none());
    assert!(get_sgml_public(&catal, "\t\n").is_none());
    // sgml_resolve with an empty pubid therefore falls through to the sysid.
    assert_eq!(sgml_resolve(&catal, Some(""), Some("")), Some(e.as_str()));
}

#[test]
fn the_type_check_hides_an_entry_stored_under_the_other_road() {
    let dir = scratch("resolve-type");
    let base = dir_str(&dir);
    // The hash is FIRST-WINS (a-2-a), so one key holds one entry and one type.
    let cat = write(
        &dir,
        "cat",
        "PUBLIC \"-//f//EN\" \"p.dtd\"\nSYSTEM \"-//f//EN\" \"s.dtd\"\n",
    );
    let catal = load_a_catalog(&cat).unwrap();
    let p = format!("{base}/p.dtd");
    assert_eq!(get_sgml_public(&catal, "-//f//EN"), Some(p.as_str()));
    // :2584-2585 — the SYSTEM road sees the PUBLIC entry and answers None.
    assert!(get_sgml_system(&catal, "-//f//EN").is_none());
    // :2555-2558 — and the reverse: a SYSTEM key is invisible to the PUBLIC road.
    let cat2 = write(&dir, "cat2", "SYSTEM \"k\" \"s.dtd\"\n");
    let catal2 = load_a_catalog(&cat2).unwrap();
    assert!(get_sgml_public(&catal2, "k").is_none());
    let s = format!("{base}/s.dtd");
    assert_eq!(get_sgml_system(&catal2, "k"), Some(s.as_str()));
}

// --- the XML catalog parse ---------------------------

#[test]
fn a_catalog_file_builds_its_entry_tree() {
    let dir = scratch("xml-parse");
    let base = dir_str(&dir);
    let cat = write(
        &dir,
        "cat",
        r#"<?xml version="1.0"?>
<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <public publicId="-//W3C//DTD XHTML 1.0//EN" uri="xhtml.dtd"/>
  <system systemId="http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd" uri="local-xhtml.dtd"/>
  <rewriteSystem systemIdStartString="http://example.com/" rewritePrefix="http://other.example.com/"/>
  <delegatePublic publicIdStartString="-//Example//ENTITIES Foo" catalog="foo-catalog.xml"/>
  <uri name="http://example.com/bar" uri="bar.xml"/>
  <nextCatalog catalog="sub.xml"/>
</catalog>
"#,
    );
    let root = parse_xml_catalog_file(CatalogPrefer::Public, &cat).unwrap();
    // :1361-1362 — the root entry: name NULL, value/url = the RAW filename.
    assert_eq!(root.entry_type, CatalogEntryType::Catalog);
    assert_eq!(root.name, None);
    assert_eq!(root.value.as_deref(), Some(cat.as_str()));
    assert_eq!(root.url, root.value);
    assert_eq!(root.prefer, CatalogPrefer::Public);
    let kids = &root.children;
    assert_eq!(kids.len(), 6);
    // public: the name stands as given (already normalized), value RAW,
    // url BUILT against the document URL (the catalog file's own path).
    assert_eq!(kids[0].entry_type, CatalogEntryType::Public);
    assert_eq!(kids[0].name.as_deref(), Some("-//W3C//DTD XHTML 1.0//EN"));
    assert_eq!(kids[0].value.as_deref(), Some("xhtml.dtd"));
    assert_eq!(
        kids[0].url.as_deref(),
        Some(format!("{base}/xhtml.dtd").as_str())
    );
    assert_eq!(kids[0].prefer, CatalogPrefer::Public);
    // system: absolute systemId key, relative uri built.
    assert_eq!(kids[1].entry_type, CatalogEntryType::System);
    assert_eq!(
        kids[1].name.as_deref(),
        Some("http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd")
    );
    assert_eq!(
        kids[1].url.as_deref(),
        Some(format!("{base}/local-xhtml.dtd").as_str())
    );
    // rewriteSystem: name = the start string, url = the RAW rewritePrefix
    // (absolute → verbatim, uri.c:1932-1938).
    assert_eq!(kids[2].entry_type, CatalogEntryType::RewriteSystem);
    assert_eq!(kids[2].name.as_deref(), Some("http://example.com/"));
    assert_eq!(kids[2].value.as_deref(), Some("http://other.example.com/"));
    assert_eq!(kids[2].url.as_deref(), Some("http://other.example.com/"));
    // delegatePublic: the start string is the NAME (normalized), the
    // catalog attribute is the RAW value, the url the BUILT path.
    assert_eq!(kids[3].entry_type, CatalogEntryType::DelegatePublic);
    assert_eq!(kids[3].name.as_deref(), Some("-//Example//ENTITIES Foo"));
    assert_eq!(kids[3].value.as_deref(), Some("foo-catalog.xml"));
    assert_eq!(
        kids[3].url.as_deref(),
        Some(format!("{base}/foo-catalog.xml").as_str())
    );
    // uri: name = the `name` attribute, url = the BUILT path.
    assert_eq!(kids[4].entry_type, CatalogEntryType::Uri);
    assert_eq!(kids[4].name.as_deref(), Some("http://example.com/bar"));
    assert_eq!(
        kids[4].url.as_deref(),
        Some(format!("{base}/bar.xml").as_str())
    );
    // nextCatalog (:1271): NO name attribute → a NULL name; value/url as
    // for the other catalog-bearing entries.
    assert_eq!(kids[5].entry_type, CatalogEntryType::NextCatalog);
    assert_eq!(kids[5].name, None);
    assert_eq!(kids[5].value.as_deref(), Some("sub.xml"));
    assert_eq!(
        kids[5].url.as_deref(),
        Some(format!("{base}/sub.xml").as_str())
    );
}

#[test]
fn public_and_delegate_public_names_are_normalized() {
    let dir = scratch("xml-norm");
    let base = dir_str(&dir);
    let cat = write(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <public publicId="-//Example//DTD  Foo  Bar//EN" uri="foo.dtd"/>
  <delegatePublic publicIdStartString="   " catalog="sub.xml"/>
</catalog>
"#,
    );
    let root = parse_xml_catalog_file(CatalogPrefer::None, &cat).unwrap();
    let kids = &root.children;
    // :281-285 — the doubled spaces collapse in the NAME.
    assert_eq!(kids[0].name.as_deref(), Some("-//Example//DTD Foo Bar//EN"));
    // An EMPTY normalized id becomes a NULL name (:284 `*normid != 0`) —
    // -b-c reads that as a ZERO-LENGTH prefix match (xmlstring.c:216/428).
    assert_eq!(kids[1].entry_type, CatalogEntryType::DelegatePublic);
    assert_eq!(kids[1].name, None);
    assert_eq!(
        kids[1].url.as_deref(),
        Some(format!("{base}/sub.xml").as_str())
    );
    // The root entry keeps the prefer it was created with (None here).
    assert_eq!(root.prefer, CatalogPrefer::None);
}

#[test]
fn a_non_catalog_root_is_rejected() {
    let dir = scratch("xml-root");
    let base = dir_str(&dir);
    // Wrong name (:1357).
    let cat = write(
        &dir,
        "cat",
        r#"<cataloge xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog"/>"#,
    );
    assert!(parse_xml_catalog_file(CatalogPrefer::None, &cat).is_none());
    // Right name, wrong namespace (:1359).
    let cat = write(
        &dir,
        "cat2",
        r#"<catalog xmlns="http://example.com/other"/>"#,
    );
    assert!(parse_xml_catalog_file(CatalogPrefer::None, &cat).is_none());
    // Right name, NO namespace binding — an unprefixed element is bound to
    // nothing, so cur->ns is NULL and the road is NOT_CATALOG.
    let cat = write(&dir, "cat3", "<catalog/>");
    assert!(parse_xml_catalog_file(CatalogPrefer::None, &cat).is_none());
    // A PREFIX bound to the OASIS namespace IS accepted: the C matches the
    // LOCAL name plus the ns href, and the parser stores local names.
    let cat = write(
        &dir,
        "cat4",
        r#"<c:catalog xmlns:c="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <c:system systemId="a" uri="b"/>
</c:catalog>"#,
    );
    let root = parse_xml_catalog_file(CatalogPrefer::None, &cat).unwrap();
    assert_eq!(root.children.len(), 1);
    assert_eq!(root.children[0].entry_type, CatalogEntryType::System);
    assert_eq!(
        root.children[0].url.as_deref(),
        Some(format!("{base}/b").as_str())
    );
    // Not well-formed (:928-934 → NULL).
    let cat = write(&dir, "cat5", "<catalog xmlns=");
    assert!(parse_xml_catalog_file(CatalogPrefer::None, &cat).is_none());
    // A missing file (:898-902, silently).
    assert!(parse_xml_catalog_file(CatalogPrefer::None, &format!("{base}/nope")).is_none());
    // A PI/comment before the root is skipped by the root-element walk.
    let cat = write(
        &dir,
        "cat6",
        r#"<?xml version="1.0"?>
<!-- a comment --><?pi data?><catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog"/>"#,
    );
    assert!(parse_xml_catalog_file(CatalogPrefer::None, &cat).is_some());
}

#[test]
fn a_missing_attribute_skips_the_entry_and_keeps_the_rest() {
    let dir = scratch("xml-missing");
    let cat = write(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <public uri="x.dtd"/>
  <system systemId="a"/>
  <public publicId="ok" uri="ok.dtd"/>
  <nextCatalog/>
</catalog>
"#,
    );
    let root = parse_xml_catalog_file(CatalogPrefer::None, &cat).unwrap();
    // :1148-1168 — public without publicId, system without uri and
    // nextCatalog without catalog are all skipped; only the complete one
    // stays, and the parse still SUCCEEDS.
    assert_eq!(root.children.len(), 1);
    assert_eq!(root.children[0].entry_type, CatalogEntryType::Public);
    assert_eq!(root.children[0].name.as_deref(), Some("ok"));
}

#[test]
fn a_group_propagates_its_prefer_and_lands_before_its_members() {
    let dir = scratch("xml-group");
    let cat = write(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog" prefer="public">
  <group id="g1" prefer="system">
    <public publicId="-//f//EN" uri="p.dtd"/>
    <system systemId="s" uri="s.dtd"/>
  </group>
  <public publicId="-//g//EN" uri="q.dtd"/>
</catalog>
"#,
    );
    let root = parse_xml_catalog_file(CatalogPrefer::None, &cat).unwrap();
    // The root entry keeps the prefer it was CREATED with — the C never
    // writes `parent->prefer` (:1361-1382).
    assert_eq!(root.prefer, CatalogPrefer::None);
    let kids = &root.children;
    // The group entry FIRST (:1274-1287), then its members, then the next
    // sibling — the members keep the SAME parent (:1293).
    assert_eq!(kids.len(), 4);
    assert_eq!(kids[0].entry_type, CatalogEntryType::Group);
    assert_eq!(kids[0].name.as_deref(), Some("g1"));
    assert_eq!(kids[0].prefer, CatalogPrefer::System);
    // No xml:base on the group → value/url NULL (url falls back to value,
    // both NULL).
    assert_eq!(kids[0].value, None);
    assert_eq!(kids[0].url, None);
    // The members carry the GROUP's prefer, not the root's.
    assert_eq!(kids[1].entry_type, CatalogEntryType::Public);
    assert_eq!(kids[1].prefer, CatalogPrefer::System);
    assert_eq!(kids[2].entry_type, CatalogEntryType::System);
    assert_eq!(kids[2].prefer, CatalogPrefer::System);
    // The sibling AFTER the group keeps the root's UPDATED prefer.
    assert_eq!(kids[3].entry_type, CatalogEntryType::Public);
    assert_eq!(kids[3].prefer, CatalogPrefer::Public);
}

#[test]
fn an_invalid_prefer_value_leaves_the_preference_unchanged() {
    let dir = scratch("xml-prefer");
    // Root with a bogus prefer → the children keep the PASSED-IN prefer.
    let cat = write(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog" prefer="both">
  <public publicId="a" uri="a.dtd"/>
</catalog>
"#,
    );
    let root = parse_xml_catalog_file(CatalogPrefer::System, &cat).unwrap();
    assert_eq!(root.prefer, CatalogPrefer::System);
    assert_eq!(root.children[0].prefer, CatalogPrefer::System);
    // Group with a bogus prefer → `pref = prefer` still runs (the
    // attribute is PRESENT), so the group entry takes the INCOMING prefer,
    // and the members inherit it (:1219-1234 + :1293).
    let cat2 = write(
        &dir,
        "cat2",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <group id="g" prefer="both">
    <public publicId="a" uri="a.dtd"/>
  </group>
</catalog>
"#,
    );
    let root2 = parse_xml_catalog_file(CatalogPrefer::Public, &cat2).unwrap();
    assert_eq!(root2.children[0].entry_type, CatalogEntryType::Group);
    assert_eq!(root2.children[0].prefer, CatalogPrefer::Public);
    assert_eq!(root2.children[1].prefer, CatalogPrefer::Public);
    // A group WITHOUT a prefer attribute takes PREFER_NONE for itself
    // (:1219 — `pref` is only assigned when the attribute is PRESENT), but
    // the recursion passes the INCOMING prefer unchanged (:1293), so the
    // members keep it.
    let cat3 = write(
        &dir,
        "cat3",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <group id="g">
    <public publicId="a" uri="a.dtd"/>
  </group>
</catalog>
"#,
    );
    let root3 = parse_xml_catalog_file(CatalogPrefer::Public, &cat3).unwrap();
    assert_eq!(root3.children[0].prefer, CatalogPrefer::None);
    assert_eq!(root3.children[1].prefer, CatalogPrefer::Public);
}

#[test]
fn an_empty_uri_yields_the_base_and_a_broken_one_is_skipped() {
    let dir = scratch("xml-uri");
    let base = dir_str(&dir);
    let cat = write(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <public publicId="empty" uri=""/>
  <public publicId="broken" uri="a b"/>
  <public publicId="good" uri="g.dtd"/>
</catalog>
"#,
    );
    let root = parse_xml_catalog_file(CatalogPrefer::None, &cat).unwrap();
    let kids = &root.children;
    // :1921-1928 + :1952-1961 — an EMPTY reference yields the BASE itself
    // (the catalog file's own URL, its document URL).
    assert_eq!(kids[0].entry_type, CatalogEntryType::Public);
    assert_eq!(kids[0].name.as_deref(), Some("empty"));
    assert_eq!(kids[0].value.as_deref(), Some(""));
    assert_eq!(kids[0].url.as_deref(), Some(cat.as_str()));
    // :1925-1931 + :1182-1185 — a reference that does not parse (a space
    // is not a URI character) is BROKEN and the entry is SKIPPED.
    // :1952-1961 keeps the good one.
    assert_eq!(kids.len(), 2);
    assert_eq!(kids[1].name.as_deref(), Some("good"));
    assert_eq!(
        kids[1].url.as_deref(),
        Some(format!("{base}/g.dtd").as_str())
    );
}

#[test]
fn the_entry_type_map_covers_the_ten_names() {
    assert_eq!(
        get_xml_catalog_entry_type("system"),
        CatalogEntryType::System
    );
    assert_eq!(
        get_xml_catalog_entry_type("public"),
        CatalogEntryType::Public
    );
    assert_eq!(
        get_xml_catalog_entry_type("rewriteSystem"),
        CatalogEntryType::RewriteSystem
    );
    assert_eq!(
        get_xml_catalog_entry_type("delegatePublic"),
        CatalogEntryType::DelegatePublic
    );
    assert_eq!(
        get_xml_catalog_entry_type("delegateSystem"),
        CatalogEntryType::DelegateSystem
    );
    assert_eq!(get_xml_catalog_entry_type("uri"), CatalogEntryType::Uri);
    assert_eq!(
        get_xml_catalog_entry_type("rewriteURI"),
        CatalogEntryType::RewriteUri
    );
    assert_eq!(
        get_xml_catalog_entry_type("delegateURI"),
        CatalogEntryType::DelegateUri
    );
    assert_eq!(
        get_xml_catalog_entry_type("nextCatalog"),
        CatalogEntryType::NextCatalog
    );
    assert_eq!(
        get_xml_catalog_entry_type("catalog"),
        CatalogEntryType::Catalog
    );
    // :1097 — anything else is XML_CATA_NONE.
    assert_eq!(get_xml_catalog_entry_type("foo"), CatalogEntryType::None);
    assert_eq!(get_xml_catalog_entry_type(""), CatalogEntryType::None);
}

#[test]
fn non_catalog_namespace_elements_build_no_entry() {
    let dir = scratch("xml-other");
    // :1273 — an element in the catalog namespace whose name is NOT one of
    // the ten builds NO entry (and a differently-bound element never
    // reaches the dispatch at all, :1315-1316).
    let cat = write(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <foo/>
  <group id="g"><bar/></group>
  <text/>
</catalog>
"#,
    );
    let root = parse_xml_catalog_file(CatalogPrefer::None, &cat).unwrap();
    // `foo` and `text` build nothing; the group builds its entry and its
    // non-catalog-namespace member `bar` is skipped.
    assert_eq!(root.children.len(), 1);
    assert_eq!(root.children[0].entry_type, CatalogEntryType::Group);
}

#[test]
fn fetch_parses_the_file_and_fills_the_children() {
    let dir = scratch("fetch-parse");
    let path = sub_catalog(&dir);
    let mut entry = catalog_entry(&path);
    assert!(fetch_xml_catalog_file(&mut entry));
    // :1454-1455 — the CATALOG type takes the parsed root's CHILDREN.
    assert_eq!(entry.entry_type, CatalogEntryType::Catalog);
    assert_eq!(entry.children.len(), 2);
    assert_eq!(entry.children[0].entry_type, CatalogEntryType::System);
    assert_eq!(entry.children[0].name.as_deref(), Some("a.dtd"));
    assert_eq!(entry.children[1].entry_type, CatalogEntryType::Public);
    // The entry keeps its own url.
    assert_eq!(entry.url.as_deref(), Some(path.as_str()));
}

#[test]
fn a_second_fetch_hits_the_file_hash_without_parsing() {
    let dir = scratch("fetch-hash");
    let path = sub_catalog(&dir);
    let mut first = catalog_entry(&path);
    assert!(fetch_xml_catalog_file(&mut first));
    // The file is GONE, yet a fresh entry under the same url still fills:
    // :1421-1440 answers from the hash (the first-wins add, :1467).
    std::fs::remove_file(&path).unwrap();
    let mut second = catalog_entry(&path);
    assert!(fetch_xml_catalog_file(&mut second));
    assert_eq!(second.children, first.children);
}

#[test]
fn a_failed_parse_marks_the_entry_broken_and_caches_nothing() {
    let dir = scratch("fetch-broken");
    // A non-catalog root (:1383-1389) → the parse fails → :1448-1452.
    let path = write(&dir, "sub.xml", "<html/>");
    let mut entry = catalog_entry(&path);
    assert!(!fetch_xml_catalog_file(&mut entry));
    assert_eq!(entry.entry_type, CatalogEntryType::BrokenCatalog);
    assert!(entry.children.is_empty());
    // NOT cached: rewriting the file makes the NEXT fetch succeed.
    write(
        &dir,
        "sub.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog"/>
"#,
    );
    assert!(fetch_xml_catalog_file(&mut entry));
    // :1454-1457 — the type is BROKEN now, so the entry takes the WHOLE
    // doc, not its children (the C never resets the type on success).
    assert_eq!(entry.entry_type, CatalogEntryType::BrokenCatalog);
    assert_eq!(entry.children.len(), 1);
    assert_eq!(entry.children[0].entry_type, CatalogEntryType::Catalog);
    assert_eq!(entry.children[0].url.as_deref(), Some(path.as_str()));
}

#[test]
fn an_entry_without_a_url_fails() {
    // :1408-1409 — a NULL URL answers -1 (the entry is untouched).
    let mut entry = new_catalog_entry(
        CatalogEntryType::Catalog,
        None,
        None,
        None,
        CatalogPrefer::Public,
    );
    assert!(!fetch_xml_catalog_file(&mut entry));
    assert_eq!(entry.entry_type, CatalogEntryType::Catalog);
    assert!(entry.children.is_empty());
}

#[test]
fn children_already_set_short_circuits_the_fetch() {
    // :1415-1419 — "someone else did it in the meantime": the children
    // stay as they are even though the file is MISSING (a re-parse would
    // have marked the entry broken).
    let dir = scratch("fetch-set");
    let path = format!("{}/gone.xml", dir_str(&dir));
    let mut entry = catalog_entry(&path);
    entry.children.push(new_catalog_entry(
        CatalogEntryType::SgmlSystem,
        Some("marker".to_string()),
        None,
        None,
        CatalogPrefer::None,
    ));
    assert!(fetch_xml_catalog_file(&mut entry));
    assert_eq!(entry.entry_type, CatalogEntryType::Catalog);
    assert_eq!(entry.children.len(), 1);
    assert_eq!(entry.children[0].name.as_deref(), Some("marker"));
}

#[test]
fn a_non_catalog_entry_takes_the_whole_doc_on_a_new_parse() {
    // :1456-1457 — the else branch: a DELEGATE entry (the resolve side
    // fetches those at :1712) takes the parsed root entry ITSELF.
    let dir = scratch("fetch-delegate");
    let path = sub_catalog(&dir);
    let mut entry = new_catalog_entry(
        CatalogEntryType::DelegateSystem,
        Some("http://example.com/".to_string()),
        Some(path.clone()),
        Some(path),
        CatalogPrefer::Public,
    );
    assert!(fetch_xml_catalog_file(&mut entry));
    assert_eq!(entry.children.len(), 1);
    let doc = &entry.children[0];
    assert_eq!(doc.entry_type, CatalogEntryType::Catalog);
    assert_eq!(doc.url.as_deref(), entry.url.as_deref());
    assert_eq!(doc.children.len(), 2);
    assert_eq!(doc.children[0].entry_type, CatalogEntryType::System);
}

#[test]
fn a_fresh_entry_starts_at_depth_zero() {
    // catalog.c:304 — xmlNewCatalogEntry sets depth = 0; the resolve
    // side (a-2-b-c-b/c) guards on it, so every construction road must
    // start there.
    let entry = new_catalog_entry(
        CatalogEntryType::System,
        Some("a".to_string()),
        Some("b".to_string()),
        None,
        CatalogPrefer::None,
    );
    assert_eq!(entry.depth.get(), 0);
    let deferred = catalog_entry("x.xml");
    assert_eq!(deferred.depth.get(), 0);
    // A copy stands for the same entry of the C's one tree for the file.
    let copy = entry.clone();
    copy.depth.set(3);
    assert_eq!(entry.depth.get(), 3);
}

#[test]
fn rewrite_system_takes_the_longest_prefix_and_appends_the_tail() {
    let dir = scratch("ei-rewrite");
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <rewriteSystem systemIdStartString="http://example.com/" rewritePrefix="http://a.test/"/>
  <rewriteSystem systemIdStartString="http://example.com/foo/" rewritePrefix="http://b.test/"/>
</catalog>"#,
    );
    // The LONGEST matching prefix wins (:1659-1666); the result is the
    // prefix URL + the sysID tail (:1683-1685).
    assert_eq!(
        xml_catalog_list_resolve(
            &mut catal.xml_entries,
            None,
            Some("http://example.com/foo/bar.dtd")
        ),
        Some(ResolveHit::Found("http://b.test/bar.dtd".to_string()))
    );
    // A sysID matching only the SHORTER prefix uses that one.
    assert_eq!(
        xml_catalog_list_resolve(
            &mut catal.xml_entries,
            None,
            Some("http://example.com/bar.dtd")
        ),
        Some(ResolveHit::Found("http://a.test/bar.dtd".to_string()))
    );
}

#[test]
fn a_delegate_resolves_through_its_sub_catalog() {
    let dir = scratch("ei-delegate-resolve");
    write(
        &dir,
        "sub.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <system systemId="http://example.com/foo.dtd" uri="local.dtd"/>
</catalog>"#,
    );
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <delegateSystem systemIdStartString="http://example.com/" catalog="sub.xml"/>
</catalog>"#,
    );
    // The delegate matches; its sub-catalog has the SYSTEM exact match, so
    // the sub-resolve returns it (:1718-1723).
    assert_eq!(
        xml_catalog_list_resolve(
            &mut catal.xml_entries,
            None,
            Some("http://example.com/foo.dtd")
        ),
        Some(ResolveHit::Found(format!("{}/local.dtd", dir_str(&dir))))
    );
}

#[test]
fn delegate_public_needs_the_public_prefer_and_a_null_name_matches_all() {
    let dir = scratch("ei-delegpub");
    // prefer="system" on the root → the delegate child's prefer is System,
    // so the DELEGATE_PUBLIC case (:1754) does NOT count it → no delegate
    // road, no cut → resolves to NULL.
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog" prefer="system">
  <delegatePublic publicIdStartString="-//f//" catalog="nope.xml"/>
</catalog>"#,
    );
    assert!(xml_catalog_list_resolve(&mut catal.xml_entries, Some("-//f//EN"), None).is_none());
    // prefer="public" + an EMPTY start string (normalizes to a NULL name,
    // :284): match_prefix(_, None) matches EVERY pubID (:1753's quirk), so
    // the delegate road runs and the missing sub-catalog yields the cut.
    let mut catal2 = xml_catalog(
        &dir,
        "cat2",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog" prefer="public">
  <delegatePublic publicIdStartString="   " catalog="nope.xml"/>
</catalog>"#,
    );
    assert_eq!(
        xml_catalog_list_resolve(&mut catal2.xml_entries, Some("-//anything//EN"), None),
        Some(ResolveHit::Break)
    );
}

#[test]
fn the_list_side_guards_the_empty_chain_and_both_absent_ids() {
    let dir = scratch("list-guards");
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <system systemId="a.dtd" uri="a.dtd"/>
</catalog>"#,
    );
    // :2003-2004 — an empty chain ≡ the C's NULL list.
    let mut empty: Vec<CatalogEntry> = Vec::new();
    assert!(xml_catalog_list_resolve(&mut empty, Some("a.dtd"), None).is_none());
    // :2005-2006 — neither identifier → nothing to resolve.
    assert!(xml_catalog_list_resolve(&mut catal.xml_entries, None, None).is_none());
    // The EI side's empty-chain guard (defensive; the C would deref NULL).
    assert!(xml_catalog_resolve(&mut empty, Some("a.dtd"), None).is_none());
}

#[test]
fn the_list_side_normalizes_and_an_empty_result_is_null() {
    let dir = scratch("list-norm");
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <public publicId="a b" uri="ab.dtd"/>
</catalog>"#,
    );
    let base = dir_str(&dir);
    // A doubled-space pubID normalizes to "a b" (:2008-2010) and matches.
    assert_eq!(
        xml_catalog_list_resolve(&mut catal.xml_entries, Some("a  b"), None),
        Some(ResolveHit::Found(format!("{base}/ab.dtd")))
    );
    // An all-blank pubID normalizes to EMPTY → NULL (:2010) → the EI side's
    // pubID block is skipped → nothing.
    assert!(xml_catalog_list_resolve(&mut catal.xml_entries, Some("   "), None).is_none());
}

#[test]
fn a_next_catalog_resolves_through_its_sub_catalog() {
    let dir = scratch("list-nextcat");
    write(
        &dir,
        "sub.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <public publicId="-//f//EN" uri="f.dtd"/>
</catalog>"#,
    );
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <nextCatalog catalog="sub.xml"/>
</catalog>"#,
    );
    let base = dir_str(&dir);
    // The nextCatalog's sub-catalog has the PUBLIC exact match; the
    // sub-resolve (pubID, sysID NULL) finds it (:1822-1825).
    assert_eq!(
        xml_catalog_list_resolve(&mut catal.xml_entries, Some("-//f//EN"), None),
        Some(ResolveHit::Found(format!("{base}/f.dtd")))
    );
}

#[test]
fn rewrite_uri_takes_the_longest_prefix_and_appends_the_tail() {
    let dir = scratch("uri-rewrite");
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <rewriteURI uriStartString="http://example.com/" rewritePrefix="http://a.test/"/>
  <rewriteURI uriStartString="http://example.com/foo/" rewritePrefix="http://b.test/"/>
</catalog>"#,
    );
    // The LONGEST matching prefix wins (:1890-1897); the result is the
    // prefix URL + the uri tail (:1914-1916).
    assert_eq!(
        xml_catalog_list_resolve_uri(&mut catal.xml_entries, "http://example.com/foo/bar.dtd"),
        Some(ResolveHit::Found("http://b.test/bar.dtd".to_string()))
    );
    // A uri matching only the SHORTER prefix uses that one.
    assert_eq!(
        xml_catalog_list_resolve_uri(&mut catal.xml_entries, "http://example.com/bar.dtd"),
        Some(ResolveHit::Found("http://a.test/bar.dtd".to_string()))
    );
    // An exact uri equal to the whole prefix appends nothing (:1916).
    assert_eq!(
        xml_catalog_list_resolve_uri(&mut catal.xml_entries, "http://example.com/"),
        Some(ResolveHit::Found("http://a.test/".to_string()))
    );
    // No prefix matches → NULL (:1979).
    assert!(xml_catalog_list_resolve_uri(&mut catal.xml_entries, "http://other.test/x").is_none());
}

#[test]
fn the_delegate_uri_road_resolves_and_a_missing_catalog_cuts() {
    let dir = scratch("uri-delegate");
    write(
        &dir,
        "sub.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="http://example.com/foo.dtd" uri="local.dtd"/>
</catalog>"#,
    );
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <delegateURI uriStartString="http://example.com/" catalog="sub.xml"/>
</catalog>"#,
    );
    // The delegate matches; the sub-catalog (the WHOLE parsed root, fetched
    // at :1942-1944) holds the URI exact match, so the sub-resolve answers
    // (:1949-1952).
    assert_eq!(
        xml_catalog_list_resolve_uri(&mut catal.xml_entries, "http://example.com/foo.dtd"),
        Some(ResolveHit::Found(format!("{}/local.dtd", dir_str(&dir))))
    );
    // A MISSING sub-catalog: the fetch fails (BrokenCatalog, no children), so
    // no sub-resolve runs and the cut algorithm answers BREAK (:1957-1960).
    let mut catal2 = xml_catalog(
        &dir,
        "cat2",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <delegateURI uriStartString="http://example.com/" catalog="nope.xml"/>
</catalog>"#,
    );
    assert_eq!(
        xml_catalog_list_resolve_uri(&mut catal2.xml_entries, "http://example.com/foo.dtd"),
        Some(ResolveHit::Break)
    );
}

#[test]
fn the_delegate_count_sees_only_delegate_uri_but_the_road_also_tries_system() {
    let dir = scratch("uri-deleg-quirk");
    // :1898-1901 counts ONLY DELEGATE_URI, so a matching DELEGATE_SYSTEM
    // alone takes NO delegate road (:1919) → NULL (:1979) — not the cut.
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <delegateSystem systemIdStartString="http://example.com/" catalog="nope.xml"/>
</catalog>"#,
    );
    assert!(xml_catalog_list_resolve_uri(&mut catal.xml_entries, "http://example.com/x").is_none());
    // Once a DELEGATE_URI counts, the road's loop (:1929-1930) ALSO accepts
    // the DELEGATE_SYSTEM entry — and it comes FIRST, so its sub-catalog
    // answers before the URI delegate is ever tried.
    write(
        &dir,
        "sub.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="http://example.com/x" uri="found.dtd"/>
</catalog>"#,
    );
    let mut catal2 = xml_catalog(
        &dir,
        "cat2",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <delegateSystem systemIdStartString="http://example.com/" catalog="sub.xml"/>
  <delegateURI uriStartString="http://example.com/" catalog="nope.xml"/>
</catalog>"#,
    );
    assert_eq!(
        xml_catalog_list_resolve_uri(&mut catal2.xml_entries, "http://example.com/x"),
        Some(ResolveHit::Found(format!("{}/found.dtd", dir_str(&dir))))
    );
}

#[test]
fn a_next_catalog_resolves_a_uri_through_its_sub_catalog() {
    let dir = scratch("uri-nextcat");
    write(
        &dir,
        "sub.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="http://example.com/f.dtd" uri="f.dtd"/>
</catalog>"#,
    );
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <nextCatalog catalog="sub.xml"/>
</catalog>"#,
    );
    // The nextCatalog road (:1962-1977) fetches the sub-catalog and the
    // sub-resolve finds the URI exact match (:1970-1972).
    assert_eq!(
        xml_catalog_list_resolve_uri(&mut catal.xml_entries, "http://example.com/f.dtd"),
        Some(ResolveHit::Found(format!("{}/f.dtd", dir_str(&dir))))
    );
    // A nextCatalog whose file is MISSING answers nothing (:1969).
    let mut catal2 = xml_catalog(
        &dir,
        "cat2",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <nextCatalog catalog="nope2.xml"/>
</catalog>"#,
    );
    assert!(
        xml_catalog_list_resolve_uri(&mut catal2.xml_entries, "http://example.com/f.dtd").is_none()
    );
}

#[test]
fn the_uri_side_reads_depth_only_and_the_list_side_has_no_child_check() {
    let dir = scratch("uri-depth");
    // :1868 — the guard is a READ: over the cap the call answers None and
    // the depth is UNTOUCHED (no increment, no decrement — no leak road).
    let mut chain = vec![new_catalog_entry(
        CatalogEntryType::Uri,
        Some("x".to_string()),
        Some("x.dtd".to_string()),
        None,
        CatalogPrefer::None,
    )];
    chain[0].depth.set(MAX_CATAL_DEPTH + 1);
    assert!(xml_catalog_resolve_uri(&mut chain, "x").is_none());
    assert_eq!(chain[0].depth.get(), MAX_CATAL_DEPTH + 1);
    // Exactly the cap is NOT over it (:1868 `>`), so the match answers.
    chain[0].depth.set(MAX_CATAL_DEPTH);
    assert_eq!(
        xml_catalog_resolve_uri(&mut chain, "x"),
        Some(ResolveHit::Found("x.dtd".to_string()))
    );
    assert_eq!(chain[0].depth.get(), MAX_CATAL_DEPTH);

    // The list side (:2111-2123) has NO child-head depth check — the EI side's
    // :2061 does — so a DISABLED first catalog does not stop the loop: the
    // second one still resolves.
    let sub = write(
        &dir,
        "sub.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="z" uri="z.dtd"/>
</catalog>"#,
    );
    let mut dead = new_catalog_entry(
        CatalogEntryType::Catalog,
        None,
        None,
        None,
        CatalogPrefer::Public,
    );
    dead.children.push(new_catalog_entry(
        CatalogEntryType::Uri,
        Some("z".to_string()),
        Some("z.dtd".to_string()),
        None,
        CatalogPrefer::None,
    ));
    dead.children[0].depth.set(MAX_CATAL_DEPTH + 1);
    let mut two = vec![dead, catalog_entry(&sub)];
    assert_eq!(
        xml_catalog_list_resolve_uri(&mut two, "z"),
        Some(ResolveHit::Found(format!("{}/z.dtd", dir_str(&dir))))
    );
}

#[test]
fn the_type_dispatch_hides_the_other_half_of_the_catalog() {
    let dir = scratch("d-type");
    let base = dir_str(&dir);
    // An SGML-classified catalog whose xml chain holds a REAL sub-catalog:
    // the dispatch is on the TYPE (:2785/:2820/:2867/:2902), so the chain is
    // never walked — and the load side never re-classifies (:2737, a-2-a).
    let sub = write(
        &dir,
        "sub.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <system systemId="a.dtd" uri="xml-a.dtd"/>
</catalog>"#,
    );
    let cat = write(&dir, "cat", "SYSTEM \"b.dtd\" \"sgml-b.dtd\"\n");
    let mut catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.catalog_type, CatalogType::Sgml);
    catal.xml_entries.push(catalog_entry(&sub));
    assert_eq!(
        xml_a_catalog_resolve_system(&mut catal, Some("b.dtd")),
        Some(format!("{base}/sgml-b.dtd"))
    );
    // The sysID only the XML sub-catalog knows is a MISS here (nothing is
    // fetched: the chain is not walked).
    assert!(xml_a_catalog_resolve_system(&mut catal, Some("a.dtd")).is_none());
    assert!(xml_a_catalog_resolve_uri(&mut catal, Some("a.dtd")).is_none());
    // The mirror: an XML-classified catalog whose SGML hash holds an entry —
    // the hash is never consulted on the XML road either.
    let cat2 = write(
        &dir,
        "cat2",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <system systemId="a.dtd" uri="xml-a.dtd"/>
</catalog>"#,
    );
    let mut xml_catal = load_a_catalog(&cat2).unwrap();
    xml_catal.sgml.insert(
        "a.dtd".to_string(),
        new_catalog_entry(
            CatalogEntryType::SgmlSystem,
            Some("a.dtd".to_string()),
            Some("hash-a.dtd".to_string()),
            None,
            CatalogPrefer::None,
        ),
    );
    assert_eq!(
        xml_a_catalog_resolve_system(&mut xml_catal, Some("a.dtd")),
        Some(format!("{base}/xml-a.dtd"))
    );
    assert_eq!(
        xml_a_catalog_resolve(&mut xml_catal, None, Some("a.dtd")),
        Some(format!("{base}/xml-a.dtd"))
    );
}

#[test]
fn load_external_entity_url_keeps_an_existing_name_and_canonicalises_a_missing_one() {
    let dir = scratch("loader-url");
    let file = write(&dir, "here3.dtd", "<!ELEMENT root EMPTY>");
    // :4018 — an existing local file goes to the loader AS GIVEN.
    assert_eq!(load_external_entity_url(&file), file);
    // A DIRECTORY counts as existing too (check_filename answers 2).
    let dir_path = dir_str(&dir);
    assert_eq!(load_external_entity_url(&dir_path), dir_path);
    // The same gate the hook runs on, through the two prefixes.
    let prefixed = format!("file://localhost/{file}");
    assert_eq!(load_external_entity_url(&prefixed), prefixed);
    // :4004-4008 — a MISSING name is canonicalised. A plain relative name is
    // already a valid URI reference, so the answer is the name itself.
    assert_eq!(
        load_external_entity_url("no_such_m30exa2cc.dtd"),
        "no_such_m30exa2cc.dtd"
    );
    assert_eq!(
        load_external_entity_url("file:///no_such.dtd"),
        "file:///no_such.dtd"
    );
    // A backslash is not a URI character, so the canonicalisation of a Windows
    // build turns it into '/' (uri-2.11.9.c:2496-2512).
    let slashed = if cfg!(windows) {
        "sub/no_such.dtd"
    } else {
        "sub\\no_such.dtd"
    };
    assert_eq!(load_external_entity_url("sub\\no_such.dtd"), slashed);
    // An absolute Windows path also gains the `file:` scheme (:2521-2529).
    if cfg!(windows) {
        assert_eq!(
            load_external_entity_url("C:\\no_such_m30exa2cc\\in.xml"),
            "file:/C:/no_such_m30exa2cc/in.xml"
        );
    }
}
