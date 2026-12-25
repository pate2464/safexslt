//! Tests: xml.

use super::*;

#[test]
fn an_xml_catalog_and_missing_identifiers_resolve_to_nothing() {
    let dir = scratch("resolve-xml");
    let cat = write(&dir, "cat", "<?xml version=\"1.0\"?>\n<catalog/>\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.catalog_type, CatalogType::Xml);
    // :2600 does NOT check the catalog type (the dispatch is the caller's): an XML catalog reaching
    // the SGML road finds its EMPTY
    // hash and answers None.
    assert!(sgml_resolve(&catal, Some("-//f//EN"), Some("x")).is_none());
    // :2604-2615 — with NEITHER identifier no lookup runs at all, and a
    // sysid that misses answers None.
    let cat2 = write(&dir, "cat2", "SYSTEM \"k\" \"s.dtd\"\n");
    let catal2 = load_a_catalog(&cat2).unwrap();
    assert!(sgml_resolve(&catal2, None, None).is_none());
    assert!(sgml_resolve(&catal2, None, Some("nope")).is_none());
    // The catalog's own key is a SYSTEM one, so the PUBLIC road misses it
    // and the resolve falls through to... nothing (the sysid is absent).
    assert!(get_sgml_public(&catal2, "k").is_none());
}

#[test]
fn a_groups_xml_base_moves_its_members_urls_and_stays_raw_on_itself() {
    let dir = scratch("xml-groupbase");
    let base = dir_str(&dir);
    let cat = write(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <group id="g1" xml:base="sub/">
    <public publicId="-//f//EN" uri="p.dtd"/>
  </group>
  <public publicId="-//g//EN" uri="q.dtd"/>
</catalog>
"#,
    );
    let root = parse_xml_catalog_file(CatalogPrefer::None, &cat).unwrap();
    let kids = &root.children;
    // The group's own url is the RAW xml:base (:1236-1237 — url falls back
    // to value, and the C never builds it).
    assert_eq!(kids[0].entry_type, CatalogEntryType::Group);
    assert_eq!(kids[0].value.as_deref(), Some("sub/"));
    assert_eq!(kids[0].url.as_deref(), Some("sub/"));
    // The member's base walks UP through the group's xml:base
    // (xmlNodeGetBase, tree.c:5042-5052) and the uri merges under it.
    assert_eq!(
        kids[1].url.as_deref(),
        Some(format!("{base}/sub/p.dtd").as_str())
    );
    // The sibling outside the group is unaffected.
    assert_eq!(
        kids[2].url.as_deref(),
        Some(format!("{base}/q.dtd").as_str())
    );
}

// -----------------------------------------------------------------------
// The resolve state.
// -----------------------------------------------------------------------

#[test]
fn unwrap_urn_requires_the_twelve_byte_prefix() {
    // :823-824 — xmlStrncmp non-zero → NULL.
    assert!(unwrap_urn("").is_none());
    assert!(unwrap_urn("urn:publicid").is_none()); // one byte short.
    assert!(unwrap_urn("urn:PUBLICID:x").is_none()); // case matters.
    assert!(unwrap_urn("xurn:publicid:x").is_none());
    assert!(unwrap_urn("urn:publicidX").is_none());
    // :825 — the prefix ALONE unwraps to the EMPTY string (result[0] = 0).
    assert_eq!(unwrap_urn("urn:publicid:").as_deref(), Some(""));
}

#[test]
fn unwrap_urn_expands_plus_colon_semicolon() {
    // :830-840 — the three single-char expansions.
    assert_eq!(unwrap_urn("urn:publicid:a+b").as_deref(), Some("a b"));
    assert_eq!(unwrap_urn("urn:publicid:a:b").as_deref(), Some("a//b"));
    assert_eq!(unwrap_urn("urn:publicid:a;b").as_deref(), Some("a::b"));
    // A realistic pubid-shaped URN passes through unchanged.
    assert_eq!(
        unwrap_urn("urn:publicid:-//W3C//DTD XHTML 1.0//EN").as_deref(),
        Some("-//W3C//DTD XHTML 1.0//EN")
    );
}

#[test]
fn unwrap_urn_decodes_the_eight_escapes_uppercase_only() {
    // :841-863 — the table, UPPERCASE hex only.
    assert_eq!(unwrap_urn("urn:publicid:%2B").as_deref(), Some("+"));
    assert_eq!(unwrap_urn("urn:publicid:%3A").as_deref(), Some(":"));
    assert_eq!(unwrap_urn("urn:publicid:%2F").as_deref(), Some("/"));
    assert_eq!(unwrap_urn("urn:publicid:%3B").as_deref(), Some(";"));
    assert_eq!(unwrap_urn("urn:publicid:%27").as_deref(), Some("'"));
    assert_eq!(unwrap_urn("urn:publicid:%3F").as_deref(), Some("?"));
    assert_eq!(unwrap_urn("urn:publicid:%23").as_deref(), Some("#"));
    assert_eq!(unwrap_urn("urn:publicid:%25").as_deref(), Some("%"));
    // Mixed case is NOT an escape (:842 checks '2' AND 'B' exactly).
    assert_eq!(unwrap_urn("urn:publicid:%2b").as_deref(), Some("%2b"));
    assert_eq!(unwrap_urn("urn:publicid:%3a").as_deref(), Some("%3a"));
    // A '%' that is not one of the eight copies literally and consumes
    // only the '%' (:858-862 — the `continue` skips the urn += 3).
    assert_eq!(unwrap_urn("urn:publicid:%zz").as_deref(), Some("%zz"));
    assert_eq!(unwrap_urn("urn:publicid:a%b").as_deref(), Some("a%b"));
    // Truncated escapes at the END: urn[2] reads the terminator (0) →
    // no match → the literal road (byte_at mirrors the NUL read).
    assert_eq!(unwrap_urn("urn:publicid:%2").as_deref(), Some("%2"));
    assert_eq!(unwrap_urn("urn:publicid:%").as_deref(), Some("%"));
    // An escape followed by more text consumes exactly three bytes.
    assert_eq!(unwrap_urn("urn:publicid:%2Bx").as_deref(), Some("+x"));
}

#[test]
fn unwrap_urn_caps_the_result_at_1998_bytes() {
    // :828-829 — the loop breaks once out.len() > 2000 - 4 = 1996, and
    // the last expansion writes two bytes, so the result is <= 1998.
    // 1500 colons would want 3000 '/' — the cap cuts at 1998.
    let long = "urn:publicid:".to_string() + &":".repeat(1500);
    let out = unwrap_urn(&long).unwrap();
    assert_eq!(out.len(), 1998);
    assert!(out.chars().all(|c| c == '/'));
    // The cap is checked BEFORE each byte: 1996 plain bytes pass (1996 is
    // NOT > 1996), then a colon expansion takes it to exactly 1998.
    let exact = "urn:publicid:".to_string() + &"a".repeat(1996) + ":";
    let out2 = unwrap_urn(&exact).unwrap();
    assert_eq!(out2.len(), 1998);
    assert!(out2.starts_with(&"a".repeat(1996)));
    assert_eq!(&out2[1996..], "//");
    // One past: 1997 plain bytes reach 1997, the next check breaks.
    let over = "urn:publicid:".to_string() + &"a".repeat(1997);
    let out3 = unwrap_urn(&over).unwrap();
    assert_eq!(out3.len(), 1997);
    assert!(out3.chars().all(|c| c == 'a'));
}

#[test]
fn match_prefix_covers_the_null_and_empty_name_roads() {
    // The NULL-name quirk: xmlStrlen(NULL) = 0 → xmlStrncmp(len 0) = 0 →
    // an entry with a NULL name matches EVERY id (:1753's road).
    assert!(match_prefix("anything", None));
    assert!(match_prefix("", None));
    // An EMPTY name matches the same way (xmlStrlen("") = 0).
    assert!(match_prefix("abc", Some("")));
    // A real prefix matches; a longer name never does (the C compares the
    // id's NUL against the name's byte → non-zero).
    assert!(match_prefix("abc", Some("ab")));
    assert!(match_prefix("abc", Some("abc")));
    assert!(!match_prefix("abc", Some("abcd")));
    assert!(!match_prefix("abc", Some("abx")));
    assert!(!match_prefix("", Some("a")));
}

#[test]
fn system_and_public_exact_matches_return_their_urls() {
    let dir = scratch("ei-exact");
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <system systemId="a.dtd" uri="local-a.dtd"/>
  <public publicId="-//f//EN" uri="f.dtd"/>
</catalog>"#,
    );
    let base = dir_str(&dir);
    // The CATALOG loop fetches the deferred entry, then the EI side's SYSTEM
    // exact match (:1650-1657) returns at once.
    assert_eq!(
        xml_catalog_list_resolve(&mut catal.xml_entries, None, Some("a.dtd")),
        Some(ResolveHit::Found(format!("{base}/local-a.dtd")))
    );
    // The PUBLIC exact match (:1744-1750).
    assert_eq!(
        xml_catalog_list_resolve(&mut catal.xml_entries, Some("-//f//EN"), None),
        Some(ResolveHit::Found(format!("{base}/f.dtd")))
    );
    // Every answer decrements the head's depth back to 0 (:1655/:1748/:1835).
    assert_eq!(catal.xml_entries[0].children[0].depth.get(), 0);
}

#[test]
fn a_delegate_with_a_missing_sub_catalog_returns_the_cut_break() {
    let dir = scratch("ei-cut");
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <delegateSystem systemIdStartString="http://example.com/" catalog="nope.xml"/>
</catalog>"#,
    );
    // The delegate matches, but its sub-catalog file is MISSING: the fetch
    // fails (BrokenCatalog, no children), so no sub-resolve runs and the
    // cut algorithm answers BREAK (:1731-1732).
    assert_eq!(
        xml_catalog_list_resolve(
            &mut catal.xml_entries,
            None,
            Some("http://example.com/foo.dtd")
        ),
        Some(ResolveHit::Break)
    );
    // The cut road decrements the head's depth back to 0 (:1731).
    assert_eq!(catal.xml_entries[0].children[0].depth.get(), 0);
}

#[test]
fn the_leak_road_returns_without_decrementing() {
    // :1826-1827 — after a nextCatalog sub-resolve answers NULL above the
    // depth cap, the head returns WITHOUT decrementing; its depth stays
    // high and the head is disabled for every later resolve.
    let mut chain = vec![new_catalog_entry(
        CatalogEntryType::NextCatalog,
        None,
        None,
        None,
        CatalogPrefer::Public,
    )];
    // Pre-fill the children so the fetch short-circuits (:1415-1419); the
    // child is a SYSTEM the sub-resolve skips (no CATALOG entries → NULL).
    chain[0].children.push(new_catalog_entry(
        CatalogEntryType::System,
        Some("other.dtd".to_string()),
        None,
        None,
        CatalogPrefer::None,
    ));
    // depth 50 → the guard passes (:1631), the increment makes it 51, and
    // the leak road's check (:1826, 51 > 50) fires.
    chain[0].depth.set(MAX_CATAL_DEPTH);
    assert!(xml_catalog_resolve(&mut chain, None, Some("missing.dtd")).is_none());
    // THE LEAK: the depth stays 51, NOT decremented.
    assert_eq!(chain[0].depth.get(), MAX_CATAL_DEPTH + 1);
    // A later resolve is disabled by the guard (:1631 — 51 > 50 → NULL) and
    // the depth stays stuck.
    assert!(xml_catalog_resolve(&mut chain, None, Some("missing.dtd")).is_none());
    assert_eq!(chain[0].depth.get(), MAX_CATAL_DEPTH + 1);
}

#[test]
fn the_pubid_urn_road_unwraps_and_recurses() {
    let dir = scratch("list-urn-pub");
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <public publicId="-//f//EN" uri="f.dtd"/>
</catalog>"#,
    );
    let base = dir_str(&dir);
    // :2012-2028 — the pubID URN unwraps to "-//f//EN" and the recursion
    // finds the PUBLIC exact match.
    assert_eq!(
        xml_catalog_list_resolve(&mut catal.xml_entries, Some("urn:publicid:-//f//EN"), None),
        Some(ResolveHit::Found(format!("{base}/f.dtd")))
    );
}

#[test]
fn the_sysid_urn_road_drops_the_urn_when_pubid_equals_it() {
    let dir = scratch("list-urn-drop");
    let base = dir_str(&dir);
    // pubID "x", sysID "urn:publicid:x" → urnID "x" == pubID → the URN is
    // DROPPED (:2041-2042): the recursion passes (pubID "x", sysID NULL),
    // which finds the PUBLIC exact match.
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <public publicId="x" uri="x.dtd"/>
</catalog>"#,
    );
    assert_eq!(
        xml_catalog_list_resolve(&mut catal.xml_entries, Some("x"), Some("urn:publicid:x")),
        Some(ResolveHit::Found(format!("{base}/x.dtd")))
    );
    // When pubID does NOT equal the unwrapped URN, the recursion passes
    // (pubID, urnID) — the sysID becomes the unwrapped URN and the SYSTEM
    // road finds it.
    let mut catal2 = xml_catalog(
        &dir,
        "cat2",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <system systemId="y" uri="y.dtd"/>
</catalog>"#,
    );
    assert_eq!(
        xml_catalog_list_resolve(&mut catal2.xml_entries, Some("p"), Some("urn:publicid:y")),
        Some(ResolveHit::Found(format!("{base}/y.dtd")))
    );
}

// -----------------------------------------------------------------------
// The OASIS resolve algorithm: the URI pair. Same rule
// as above — every test uses its OWN scratch dir so the global file hash
// keys never collide between the parallel tests.
// -----------------------------------------------------------------------

#[test]
fn the_uri_exact_match_returns_its_url_and_a_url_less_entry_is_a_miss() {
    let dir = scratch("uri-exact");
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="http://example.com/a.dtd" uri="local-a.dtd"/>
</catalog>"#,
    );
    // The list side fetches the deferred entry (:2113-2115), then the URI
    // side's exact match (:1882-1888) returns at once.
    assert_eq!(
        xml_catalog_list_resolve_uri(&mut catal.xml_entries, "http://example.com/a.dtd"),
        Some(ResolveHit::Found(format!("{}/local-a.dtd", dir_str(&dir))))
    );
    // A miss, and the URI side NEVER touches the depth (:1868 is a READ).
    assert!(
        xml_catalog_list_resolve_uri(&mut catal.xml_entries, "http://example.com/b.dtd").is_none()
    );
    assert_eq!(catal.xml_entries[0].depth.get(), 0);
    assert_eq!(catal.xml_entries[0].children[0].depth.get(), 0);
    // :1887 — xmlStrdup(NULL) answers NULL, so a URL-less URI entry misses.
    let mut chain = vec![new_catalog_entry(
        CatalogEntryType::Uri,
        Some("x".to_string()),
        None,
        None,
        CatalogPrefer::None,
    )];
    assert!(xml_catalog_resolve_uri(&mut chain, "x").is_none());
    // :1862-1863/:2091-2092 — the empty chain ≡ the C's NULL list.
    let mut empty: Vec<CatalogEntry> = Vec::new();
    assert!(xml_catalog_resolve_uri(&mut empty, "x").is_none());
    assert!(xml_catalog_list_resolve_uri(&mut empty, "x").is_none());
}

#[test]
fn the_urn_road_wins_over_a_uri_entry_and_passes_the_id_as_pubid() {
    let dir = scratch("uri-urn");
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="urn:publicid:-//f//EN" uri="u.dtd"/>
  <public publicId="-//f//EN" uri="f.dtd"/>
</catalog>"#,
    );
    // :2096-2110 — the URN road runs BEFORE the CATALOG loop, so the URI
    // exact match above is never consulted: the unwrapped "-//f//EN" becomes
    // the PUBID and the EI list side finds the PUBLIC exact match.
    assert_eq!(
        xml_catalog_list_resolve_uri(&mut catal.xml_entries, "urn:publicid:-//f//EN"),
        Some(ResolveHit::Found(format!("{}/f.dtd", dir_str(&dir))))
    );
    // An expansion that STILL starts with the prefix (%3A keeps a literal
    // ':') unwraps AGAIN inside that call (:2012-2028) — the EI side has no
    // depth counter, and neither does this road.
    let mut catal2 = xml_catalog(
        &dir,
        "cat2",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <public publicId="-//g//EN" uri="g.dtd"/>
</catalog>"#,
    );
    assert_eq!(
        xml_catalog_list_resolve_uri(
            &mut catal2.xml_entries,
            "urn:publicid:urn%3Apublicid%3A-//g//EN"
        ),
        Some(ResolveHit::Found(format!("{}/g.dtd", dir_str(&dir))))
    );
    // A non-URN uri takes the CATALOG loop unchanged.
    assert!(xml_catalog_list_resolve_uri(&mut catal2.xml_entries, "urn:publi").is_none());
}

#[test]
fn the_xml_wrappers_answer_and_the_cut_break_becomes_null() {
    let dir = scratch("d-xml");
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <system systemId="a.dtd" uri="local-a.dtd"/>
  <public publicId="-//f//EN" uri="f.dtd"/>
  <delegateSystem systemIdStartString="http://cut.test/" catalog="nope.xml"/>
</catalog>"#,
    );
    let base = dir_str(&dir);
    // :2786 — the SYSTEM exact match through the wrapper.
    assert_eq!(
        xml_a_catalog_resolve_system(&mut catal, Some("a.dtd")),
        Some(format!("{base}/local-a.dtd"))
    );
    // :2821 — the PUBLIC wrapper (sysID NULL).
    assert_eq!(
        xml_a_catalog_resolve_public(&mut catal, Some("-//f//EN")),
        Some(format!("{base}/f.dtd"))
    );
    // :2868 — the complete resolution hands BOTH ids to the list side, whose
    // URN road unwraps the pubID (:2012-2028) and lands on the same entry.
    assert_eq!(
        xml_a_catalog_resolve(&mut catal, Some("urn:publicid:-//f//EN"), None),
        Some(format!("{base}/f.dtd"))
    );
    // THE BREAK CONVERSION (:2787-2788/:2869-2870): the list side answers the
    // CUT sentinel for a delegate whose sub-catalog is MISSING and the
    // wrapper turns it into a plain MISS — the only place the three-state
    // answer collapses to two.
    assert_eq!(
        xml_catalog_list_resolve(
            &mut catal.xml_entries,
            None,
            Some("http://cut.test/foo.dtd")
        ),
        Some(ResolveHit::Break)
    );
    assert!(xml_a_catalog_resolve_system(&mut catal, Some("http://cut.test/foo.dtd")).is_none());
    assert!(xml_a_catalog_resolve(&mut catal, None, Some("http://cut.test/foo.dtd")).is_none());
}

#[test]
fn the_uri_wrapper_runs_the_uri_algorithm_on_the_xml_side() {
    let dir = scratch("d-uri");
    let mut catal = xml_catalog(
        &dir,
        "cat",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="http://example.com/a.dtd" uri="local-a.dtd"/>
  <rewriteURI uriStartString="http://example.com/x/" rewritePrefix="http://other.test/"/>
  <delegateURI uriStartString="http://cut.test/" catalog="nope.xml"/>
</catalog>"#,
    );
    // :2903 — the exact <uri> match and the rewrite road.
    assert_eq!(
        xml_a_catalog_resolve_uri(&mut catal, Some("http://example.com/a.dtd")),
        Some(format!("{}/local-a.dtd", dir_str(&dir)))
    );
    assert_eq!(
        xml_a_catalog_resolve_uri(&mut catal, Some("http://example.com/x/y.dtd")),
        Some("http://other.test/y.dtd".to_string())
    );
    // The delegate cut → BREAK → NULL (:2904-2905).
    assert!(xml_a_catalog_resolve_uri(&mut catal, Some("http://cut.test/z.dtd")).is_none());
    // A miss, and the NULL guard (:2895-2896).
    assert!(xml_a_catalog_resolve_uri(&mut catal, Some("http://elsewhere.test/w.dtd")).is_none());
    assert!(xml_a_catalog_resolve_uri(&mut catal, None).is_none());
}
