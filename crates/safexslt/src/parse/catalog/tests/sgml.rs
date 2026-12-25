//! Tests: sgml.

use super::*;

#[test]
fn sgml_system_entry_expands_against_the_catalog_file() {
    let dir = scratch("sys");
    let cat = write(&dir, "cat", "SYSTEM \"missing.dtd\" \"local.dtd\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.catalog_type, CatalogType::Sgml);
    let entry = &catal.sgml["missing.dtd"];
    assert_eq!(entry.entry_type, CatalogEntryType::SgmlSystem);
    assert_eq!(entry.name.as_deref(), Some("missing.dtd"));
    // :2473 — xmlBuildURI(sysid, base): the base is the catalog FILE, so
    // the URI lands next to it.
    assert_eq!(
        entry.url.as_deref(),
        Some(format!("{}/local.dtd", dir_str(&dir)).as_str())
    );
    assert_eq!(entry.value, entry.url);
}

#[test]
fn sgml_public_entry_normalizes_its_key() {
    let dir = scratch("pub");
    let cat = write(
        &dir,
        "cat",
        "PUBLIC \"-//W3C//DTD  XHTML 1.0//EN\" \"x.dtd\"\n",
    );
    let catal = load_a_catalog(&cat).unwrap();
    // The doubled space collapses IN THE KEY (:2420-2434).
    let entry = &catal.sgml["-//W3C//DTD XHTML 1.0//EN"];
    assert_eq!(entry.entry_type, CatalogEntryType::SgmlPublic);
    assert_eq!(
        entry.url.as_deref(),
        Some(format!("{}/x.dtd", dir_str(&dir)).as_str())
    );
}

#[test]
fn xml_files_are_deferred_and_a_comment_lead_classifies_as_sgml() {
    let dir = scratch("deferred");
    let cat = write(&dir, "cat", "<?xml version=\"1.0\"?>\n<catalog/>\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.catalog_type, CatalogType::Xml);
    assert!(catal.sgml.is_empty());
    // :2709-2710 — ONE deferred entry, name/value NULL, url = the file.
    assert_eq!(catal.xml_entries.len(), 1);
    assert_eq!(catal.xml_entries[0].entry_type, CatalogEntryType::Catalog);
    assert_eq!(catal.xml_entries[0].url.as_deref(), Some(cat.as_str()));
    // A leading '-' is NOT '<' → SGML (:2691).
    let cat = write(&dir, "cat2", "-- lead --\nSYSTEM \"a\" \"b\"\n");
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.catalog_type, CatalogType::Sgml);
    assert_eq!(catal.sgml.len(), 1);
}

#[test]
fn expand_catalog_merges_sgml_and_refuses_xml_into_sgml() {
    let dir = scratch("expand");
    let cat = write(&dir, "cat", "SYSTEM \"a\" \"x\"\n");
    let mut catal = load_a_catalog(&cat).unwrap();
    let cat2 = write(&dir, "cat2", "SYSTEM \"b\" \"y\"\n");
    assert!(expand_catalog(&mut catal, &cat2));
    assert_eq!(catal.sgml.len(), 2);
    // NO re-classification (:2735-2747): an XML file expanded into an
    // SGML catalog is parsed as SGML and fails on its '<'.
    let cat3 = write(&dir, "cat3", "<catalog/>");
    assert!(!expand_catalog(&mut catal, &cat3));
    // The entries gathered before the failure STAY (C mutates as it goes).
    assert_eq!(catal.sgml.len(), 2);
    // An XML-type catalog APPENDS (:2748-2760).
    let cat4 = write(&dir, "cat4", "<catalog/>");
    let mut xml = load_a_catalog(&cat4).unwrap();
    assert!(expand_catalog(&mut xml, &cat4));
    assert_eq!(xml.xml_entries.len(), 2);
}

// --- the RESOLVE side ---------------------------------

#[test]
fn sgml_resolve_prefers_the_public_id_over_the_system_id() {
    let dir = scratch("resolve-pref");
    let cat = write(
        &dir,
        "cat",
        "SYSTEM \"sys-key\" \"s.dtd\"\nPUBLIC \"-//foo//EN\" \"p.dtd\"\n",
    );
    let catal = load_a_catalog(&cat).unwrap();
    let base = dir_str(&dir);
    // :2607-2614 — the PUBLIC road runs FIRST and its hit returns at once, so
    // a sysid that would ALSO resolve loses.
    let p = format!("{base}/p.dtd");
    let s = format!("{base}/s.dtd");
    assert_eq!(
        sgml_resolve(&catal, Some("-//foo//EN"), Some("sys-key")),
        Some(p.as_str())
    );
    // Without a public id the SYSTEM road answers (:2611-2614).
    assert_eq!(
        sgml_resolve(&catal, None, Some("sys-key")),
        Some(s.as_str())
    );
    // A public id that MISSES falls through to the system id.
    assert_eq!(
        sgml_resolve(&catal, Some("-//nope//EN"), Some("sys-key")),
        Some(s.as_str())
    );
}

// -----------------------------------------------------------------------
// The four wrappers: catalog.c:2775-2914.
// -----------------------------------------------------------------------

#[test]
fn the_sgml_wrappers_answer_from_the_hash_and_keep_their_null_guards() {
    let dir = scratch("d-sgml");
    let cat = write(
        &dir,
        "cat",
        "SYSTEM \"a.dtd\" \"local-a.dtd\"\nPUBLIC \"-//f//EN\" \"f.dtd\"\n",
    );
    let mut catal = load_a_catalog(&cat).unwrap();
    let base = dir_str(&dir);
    let a = format!("{base}/local-a.dtd");
    let f = format!("{base}/f.dtd");
    // :2792 — the SYSTEM wrapper.
    assert_eq!(
        xml_a_catalog_resolve_system(&mut catal, Some("a.dtd")),
        Some(a.clone())
    );
    // :2827 — the PUBLIC wrapper.
    assert_eq!(
        xml_a_catalog_resolve_public(&mut catal, Some("-//f//EN")),
        Some(f.clone())
    );
    // :2874 — the complete resolution: PUBLIC first, SYSTEM on a MISS.
    assert_eq!(
        xml_a_catalog_resolve(&mut catal, Some("-//f//EN"), Some("a.dtd")),
        Some(f.clone())
    );
    assert_eq!(
        xml_a_catalog_resolve(&mut catal, Some("-//nope//EN"), Some("a.dtd")),
        Some(a.clone())
    );
    // :2909 — the URI wrapper hands the URI to the SGML side AS THE SYSID:
    // it is NOT normalized and a PUBLIC entry is invisible on this road.
    assert_eq!(
        xml_a_catalog_resolve_uri(&mut catal, Some("a.dtd")),
        Some(a.clone())
    );
    assert!(xml_a_catalog_resolve_uri(&mut catal, Some("-//f//EN")).is_none());
    // The misses, and the four NULL guards (:2778/:2813/:2851/:2895 — the
    // last one is the CONJUNCTION: only BOTH ids NULL answers NULL).
    assert!(xml_a_catalog_resolve_system(&mut catal, Some("nope")).is_none());
    assert!(xml_a_catalog_resolve_public(&mut catal, Some("-//nope//EN")).is_none());
    assert!(xml_a_catalog_resolve(&mut catal, None, None).is_none());
    assert!(xml_a_catalog_resolve(&mut catal, Some("-//nope//EN"), None).is_none());
    assert!(xml_a_catalog_resolve_system(&mut catal, None).is_none());
    assert!(xml_a_catalog_resolve_public(&mut catal, None).is_none());
    assert!(xml_a_catalog_resolve_uri(&mut catal, None).is_none());
}
