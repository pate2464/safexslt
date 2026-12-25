//! Tests: global.

use super::*;
use crate::locks::LockAnyway;

#[test]
fn names_are_capped_at_ninety_nine_bytes() {
    let dir = scratch("namelen");
    // :2259-2260 — len >= 100 → NULL → -1.
    let cat = write(
        &dir,
        "cat",
        &format!("{} SYSTEM \"a\" \"b\"\n", "X".repeat(100)),
    );
    assert!(load_a_catalog(&cat).is_none());
    // A 99-byte name parses: the name scan succeeds, then the keyword's
    // missing blank (:2346-2350) breaks the WHILE → SUCCESS, nothing
    // stored. (Had the 99-byte name FAILED, parse_name's None would have
    // answered false — so `true` here proves the 99-byte name parsed.)
    let cat = write(&dir, "cat2", &"X".repeat(99));
    let catal = load_a_catalog(&cat).unwrap();
    assert!(catal.sgml.is_empty());
}

#[test]
fn deferred_load_entries_carry_the_default_prefer() {
    let dir = scratch("xml-defer-prefer");
    // :2709-2710 / :2750-2751 — the deferred XML_CATA_CATALOG entries carry
    // `xmlCatalogDefaultPrefer` (PUBLIC); the SGML entries carry NONE.
    let cat = write(&dir, "cat", "<catalog/>");
    let catal = load_a_catalog(&cat).unwrap();
    assert_eq!(catal.xml_entries[0].prefer, CatalogPrefer::Public);
    assert_eq!(catal.xml_entries[0].children.len(), 0);
    let cat2 = write(&dir, "cat2", "SYSTEM \"a\" \"b\"\n");
    let catal2 = load_a_catalog(&cat2).unwrap();
    assert_eq!(catal2.sgml["a"].prefer, CatalogPrefer::None);
}

// -----------------------------------------------------------------------
// The GLOBAL DEFAULT CATALOG. The stateful tests
// share one process global, so they live in a SINGLE #[test] (the C has no
// un-initialize road; [`reset_default_catalog`] is test-only).
// -----------------------------------------------------------------------

/// The catalog belongs to the whole process, so the tests that load one take turns.
static TURN: Mutex<()> = Mutex::new(());

pub(super) fn reset_default_catalog() {
    *default_catalog() = None;
    CATALOG_INITIALIZED.store(false, Ordering::SeqCst);
}

#[test]
fn the_path_splitter_matches_the_two_c_loops() {
    // :3151-3169 — xmlInitializeCatalog splits on BLANKS ONLY: a ';' stays
    // INSIDE the path and no byte is converted.
    assert_eq!(
        split_catalog_paths(b"/a/b;c.dtd  /d.dtd", None),
        vec!["/a/b;c.dtd".to_string(), "/d.dtd".to_string()]
    );
    // :3239-3261 — xmlLoadCatalogs also stops at PATH_SEPARATOR and skips a
    // run of them after each piece. The separator IS ';' on _WIN32 and ':'
    // everywhere else (catalog.c:47-51), so the DATA carries the platform's.
    let sep = Some(PATH_SEPARATOR);
    let sep_ch = PATH_SEPARATOR as char;
    assert_eq!(
        split_catalog_paths(format!("/a/b{sep_ch}c.dtd /d.dtd").as_bytes(), sep),
        vec![
            "/a/b".to_string(),
            "c.dtd".to_string(),
            "/d.dtd".to_string()
        ]
    );
    assert_eq!(
        split_catalog_paths(format!("/a.dtd{sep_ch}{sep_ch}/b.dtd").as_bytes(), sep),
        vec!["/a.dtd".to_string(), "/b.dtd".to_string()]
    );
    // A LEADING separator yields ONE EMPTY piece (:3245 — `xmlStrndup` of a
    // zero length is non-NULL, so `xmlLoadCatalog("")` IS called).
    assert_eq!(
        split_catalog_paths(format!("{sep_ch}/a.dtd").as_bytes(), sep),
        vec![String::new(), "/a.dtd".to_string()]
    );
    // EMPTY and blank-only values yield NO piece at all.
    assert_eq!(split_catalog_paths(b"", sep), Vec::<String>::new());
    assert_eq!(split_catalog_paths(b"   ", None), Vec::<String>::new());
    if cfg!(windows) {
        // :3247-3254 — the Win32 conversion, on THIS road only.
        assert_eq!(
            split_catalog_paths(b"C:\\a\\b.dtd", sep),
            vec!["C:/a/b.dtd".to_string()]
        );
        assert_eq!(
            split_catalog_paths(b"C:\\a\\b.dtd", None),
            vec!["C:\\a\\b.dtd".to_string()]
        );
    }
}

/// The catalog beside `C:\dir\bin\xsltproc.exe`. Only a Windows build makes a URI of a drive path.
const MODULE_CATALOG: &str = if cfg!(windows) {
    "file:/C:/dir/bin/../etc/catalog"
} else {
    r"C:\dir\bin\..\etc\catalog"
};

#[test]
fn the_win32_module_default_walks_back_to_the_last_backslash() {
    // :3127-3132 — the cursor stops at the LAST '\' and `\..\etc\catalog` is
    // written OVER it; xmlCanonicPath then yields `file:/C:/...` (ONE slash).
    assert_eq!(
        exe_default_catalog(r"C:\dir\bin\xsltproc.exe").as_deref(),
        Some(MODULE_CATALOG)
    );
    // :3129 — `p == buf`: no '\' past index 0 (or no path at all), so the
    // derivation answers NOTHING and the caller keeps the compile-time string.
    assert_eq!(exe_default_catalog("xsltproc.exe"), None);
    assert_eq!(exe_default_catalog(r"\xsltproc.exe"), None);
    assert_eq!(exe_default_catalog(""), None);
}

#[test]
fn the_default_catalog_is_built_from_the_variable_or_the_module_path() {
    // :3114-3115 + :3151-3169 — XML_CATALOG_FILES AS GIVEN, split on blanks
    // only; every piece is a deferred CATALOG entry with the default prefer.
    let catal = build_default_catalog(Some(std::ffi::OsStr::new("/a.dtd /b.dtd")), None);
    assert_eq!(catal.catalog_type, CatalogType::Xml);
    assert!(catal.sgml.is_empty());
    assert_eq!(catal.xml_entries.len(), 2);
    assert_eq!(catal.xml_entries[0].entry_type, CatalogEntryType::Catalog);
    assert_eq!(catal.xml_entries[0].url.as_deref(), Some("/a.dtd"));
    assert_eq!(catal.xml_entries[0].prefer, CatalogPrefer::Public);
    assert_eq!(catal.xml_entries[1].url.as_deref(), Some("/b.dtd"));
    // An EMPTY value builds a catalog with NO entries (:3153 — the outer loop
    // never runs). That is NOT the same as the variable being ABSENT.
    assert!(
        build_default_catalog(Some(std::ffi::OsStr::new("")), None)
            .xml_entries
            .is_empty()
    );
    // ABSENT → the Win32 module default (:3116-3141), ONE entry.
    let catal = build_default_catalog(None, Some(r"C:\dir\bin\xsltproc.exe"));
    assert_eq!(catal.xml_entries.len(), 1);
    assert_eq!(catal.xml_entries[0].url.as_deref(), Some(MODULE_CATALOG));
    // ABSENT and no derivable module path → the compile-time string.
    let catal = build_default_catalog(None, None);
    assert_eq!(
        catal.xml_entries[0].url.as_deref(),
        Some(XML_DEFAULT_CATALOG)
    );
}

#[test]
fn the_global_catalog_loads_expands_and_stays_null_when_the_file_is_missing() {
    let _turn = TURN.lock_anyway();
    let dir = scratch("c-global");
    let base = dir_str(&dir);
    let cat = write(
        &dir,
        "cat.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <system systemId="a.dtd" uri="local-a.dtd"/>
  <uri name="http://x.test/a.dtd" uri="local-a.dtd"/>
</catalog>"#,
    );
    let missing = dir_str(&dir) + "/no-such.xml";

    // :3200-3209 — the FIRST file builds the default catalog, and the resolve
    // wrappers read it (probed: `Found system match a.dtd, using .../local-a.dtd`).
    reset_default_catalog();
    assert!(load_catalog(&cat));
    assert!(initialized());
    assert_eq!(
        catalog_resolve(None, Some("a.dtd")),
        Some(format!("{base}/local-a.dtd"))
    );
    // The URI road (xmlIO.c:3900) reads the same entries.
    assert_eq!(
        catalog_resolve_uri("http://x.test/a.dtd"),
        Some(format!("{base}/local-a.dtd"))
    );
    // A miss answers None (:3347 → xmlACatalogResolve).
    assert!(catalog_resolve(None, Some("zz.dtd")).is_none());

    // :3212 — a LATER file EXPANDS the existing one (the TYPE stays the FIRST
    // file's), so both catalogs answer.
    let cat2 = write(
        &dir,
        "cat2.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <system systemId="b.dtd" uri="local-b.dtd"/>
</catalog>"#,
    );
    assert!(load_catalog(&cat2));
    assert_eq!(
        catalog_resolve(None, Some("b.dtd")),
        Some(format!("{base}/local-b.dtd"))
    );
    assert_eq!(
        catalog_resolve(None, Some("a.dtd")),
        Some(format!("{base}/local-a.dtd"))
    );

    // :3227-3262 — the CLI road: the first piece builds, the rest expand, and
    // a missing piece prints nothing (its -1 is dropped at :3255). The pieces
    // are joined with the PLATFORM separator (catalog.c:47-51 — ';' on _WIN32,
    // ':' elsewhere).
    reset_default_catalog();
    load_catalogs(Some(std::ffi::OsStr::new(&format!(
        "{cat}{}{missing}",
        PATH_SEPARATOR as char
    ))));
    assert_eq!(
        catalog_resolve(None, Some("a.dtd")),
        Some(format!("{base}/local-a.dtd"))
    );
    // A NULL value answers immediately (:3235-3236) — nothing is touched.
    load_catalogs(None);

    // :3195-3204 — a MISSING FIRST file leaves the catalog NULL while the flag
    // still goes to 1, so the resolve answers at `catal == NULL` with no
    // initialization road (probed: no "Resolve: sysID" row at all).
    reset_default_catalog();
    assert!(!load_catalog(&missing));
    assert!(initialized());
    assert!(default_catalog().is_none());
    assert!(catalog_resolve(None, Some("a.dtd")).is_none());
    assert!(catalog_resolve_uri("http://x.test/a.dtd").is_none());

    // A value made only of separators yields ONE EMPTY piece, so
    // `xmlLoadCatalog("")` runs: the flag goes to 1, the catalog stays NULL.
    // (The platform separator — ';' on _WIN32, ':' elsewhere.)
    reset_default_catalog();
    load_catalogs(Some(std::ffi::OsStr::new(
        &(PATH_SEPARATOR as char).to_string(),
    )));
    assert!(initialized());
    assert!(default_catalog().is_none());
    // An EMPTY value calls NOTHING, so the flag stays 0.
    reset_default_catalog();
    load_catalogs(Some(std::ffi::OsStr::new("")));
    assert!(!initialized());
    assert!(default_catalog().is_none());

    // The HOOK (xmlIO.c:3852) on the same global.
    reset_default_catalog();
    assert!(load_catalog(&cat));
    // :3880 + :3889-3906 — the identifier road's answer is a URI that does
    // NOT exist locally, so the URI road runs on it and REPLACES it.
    assert_eq!(
        resolve_resource_from_catalog("a.dtd", None),
        Some(format!("{base}/local-a.dtd"))
    );
    // :3880 — the pubID road: the sysID misses and the PUBLIC entry (loaded
    // SECOND, so it EXPANDED the catalog) answers.
    let cat3 = write(
        &dir,
        "cat3.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <public publicId="-//f//EN" uri="local-p.dtd"/>
</catalog>"#,
    );
    assert!(load_catalog(&cat3));
    assert_eq!(
        resolve_resource_from_catalog("miss.sys", Some("-//f//EN")),
        Some(format!("{base}/local-p.dtd"))
    );
    // :3883-3884 — a MISS falls back to the URL itself; the URI road on it
    // misses too, so the answer is the URL (the caller loads it as given).
    assert_eq!(
        resolve_resource_from_catalog("zz.dtd", None),
        Some("zz.dtd".to_string())
    );
    // :3863 — an EXISTING local file wins over the catalog: the answer is
    // None (the C returns NULL and the caller loads the URL as given).
    let here = write(&dir, "here2.dtd", "<!ELEMENT root EMPTY>");
    assert!(resolve_resource_from_catalog(&here, None).is_none());
    // The gate is per-name: the missing one still resolves.
    assert!(resolve_resource_from_catalog("a.dtd", None).is_some());

    // The NULLABLE-url hook (road (ii), the C's :13610
    // PUBLIC-only shape). The gate passes for a NULL url (xmlNoNetExists
    // answers 0), the pubID road runs with sysID NULL, and a MISS stays NULL
    // — the :3883-3884 fallback is guarded on `URL != NULL`.
    assert_eq!(
        resolve_resource_from_catalog_opt(None, Some("-//f//EN")),
        Some(format!("{base}/local-p.dtd"))
    );
    // A MISS with a NULL url has NO fallback: the answer is NULL and the
    // caller loads nothing (xmlDefaultExternalEntityLoader :3951-3955).
    assert!(resolve_resource_from_catalog_opt(None, Some("-//unknown//EN")).is_none());
    // Both ids NULL: the CONJUNCTION guard (:2851 — only BOTH NULL answers
    // NULL) fires, and with no url to fall back to the answer is NULL.
    assert!(resolve_resource_from_catalog_opt(None, None).is_none());
    // The parser's STDIN stand-in — an EMPTY url — takes the SAME pubID road
    // on a HIT (the sysID block misses on ""), but on a MISS it falls back to
    // the empty name, which simply fails to open (observably nothing).
    assert_eq!(
        resolve_resource_from_catalog_opt(Some(""), Some("-//f//EN")),
        Some(format!("{base}/local-p.dtd"))
    );
    assert_eq!(
        resolve_resource_from_catalog_opt(Some(""), Some("-//unknown//EN")),
        Some(String::new())
    );

    // Road (iii), XInclude: the two-step pair both
    // loader sites take (xinclude-2.11.9.c:411/:1725 → xmlLoadExternalEntity
    // → the hook, ID NULL). The catalog in force is the one above.
    // :4003 gate + :4018 — an EXISTING local file goes AS GIVEN, whatever the
    // catalog holds (the hook's own gate answers None, :3863).
    assert_eq!(resolve_loader_url(&here), here);
    // :4004-4008 — a MISSING href is canonicalised first; a plain relative
    // name is already a URI reference, so the hook sees it AS GIVEN and the
    // catalog's <system> entry answers (:3880).
    assert_eq!(resolve_loader_url("a.dtd"), format!("{base}/local-a.dtd"));
    // A MISS keeps the canonicalised name (:3883-3884 → :3950-3951).
    assert_eq!(resolve_loader_url("zz.dtd"), "zz.dtd");
    // On Windows a backslash href arrives at the catalog with '/' (:4004-4008).
    let slashed = if cfg!(windows) {
        "sub/zz.dtd"
    } else {
        "sub\\zz.dtd"
    };
    assert_eq!(resolve_loader_url("sub\\zz.dtd"), slashed);
    if cfg!(windows) {
        // An absolute Windows href gains the `file:` scheme, so a catalog
        // entry keyed on the canonical name is the one that matches.
        assert_eq!(
            resolve_loader_url("C:\\no_such_m30exa2ccc\\in.xml"),
            "file:/C:/no_such_m30exa2ccc/in.xml"
        );
    }

    // Road (iv): the --nonet DOUBLE application. Under NONET xmlNoNetExternalEntityLoader hooks the
    // url (xmlIO.c:4044) and then hooks the ANSWER again via xmlDefaultExternalEntityLoader (:4059
    // -> :3945), so a CHAINED catalog redirect only resolves under --nonet. The second hop's sysID
    // is the first hop's answer — the catalog uri RESOLVED on the catalog base — so the second
    // entry is keyed on the ABSOLUTE path (probed hop2-abs and probe5).
    reset_default_catalog();
    let mid_abs = format!("{base}/mid.dtd");
    let cat_chain = write(
        &dir,
        "cat-chain.xml",
        &format!(
            r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <system systemId="chain.dtd" uri="mid.dtd"/>
  <system systemId="{mid_abs}" uri="local-a.dtd"/>
</catalog>"#
        ),
    );
    assert!(load_catalog(&cat_chain));
    // NONET OFF — the hook runs ONCE: the chain stops at mid.dtd.
    assert_eq!(
        resolve_resource_from_catalog_nonet("chain.dtd", None, false),
        Some(format!("{base}/mid.dtd"))
    );
    // NONET ON — the hook runs TWICE: the chain reaches local-a.dtd.
    assert_eq!(
        resolve_resource_from_catalog_nonet("chain.dtd", None, true),
        Some(format!("{base}/local-a.dtd"))
    );
    // The NULLABLE twin (the entity-content road): the same chain answers the
    // same two ways, and a NULL-url MISS stays NULL (:3951-3955 loads nothing,
    // so the second hook never runs).
    assert_eq!(
        resolve_resource_from_catalog_opt_nonet(Some("chain.dtd"), None, false),
        Some(format!("{base}/mid.dtd"))
    );
    assert_eq!(
        resolve_resource_from_catalog_opt_nonet(Some("chain.dtd"), None, true),
        Some(format!("{base}/local-a.dtd"))
    );
    assert!(resolve_resource_from_catalog_opt_nonet(None, Some("-//unknown//EN"), true).is_none());

    // Road (v): the `--path` retry re-hooks each CANDIDATE.
    // xsltprocExternalEntityLoader (xsltproc.c:165-189) builds
    // `paths[i] + "/" + lastsegment` and hands it to the DEFAULT loader
    // (:172-173), i.e. xmlDefaultExternalEntityLoader, which runs the hook on
    // it (:3945) and opens the ANSWER (or the candidate on a miss,
    // :3950-3951). `lastsegment` stays the ORIGINAL url's (:137-143). The
    // candidate is an ABSOLUTE name (the search path), so the entry is keyed
    // on the absolute candidate — the URI road (:3889-3906) matches it
    // exactly and the redirect resolves. PATHS is thread-local, so setting it
    // here touches only this test's thread.
    reset_default_catalog();
    let cat_v = write(
        &dir,
        "cat-v.xml",
        &format!(
            r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="{base}/missing.dtd" uri="real-v.dtd"/>
</catalog>"#
        ),
    );
    assert!(load_catalog(&cat_v));
    write(&dir, "real-v.dtd", "<real-v/>");
    crate::parse::search::set_search_paths(vec![base.clone()]);
    // The asked-for url is `sub/missing.dtd`; the candidate is
    // `{base}/missing.dtd`, which the catalog redirects to real-v.dtd.
    let crate::parse::search::Found { name, bytes, .. } =
        crate::parse::search::retry_named("sub/missing.dtd", None, false)
            .expect("the candidate is re-hooked and opens");
    assert_eq!(bytes, b"<real-v/>");
    assert_eq!(name, format!("{base}/real-v.dtd"));
    // A candidate the catalog does NOT know opens itself (the miss keeps the
    // candidate, :3883-3884 -> :3950-3951).
    write(&dir, "plain-v.dtd", "<plain-v/>");
    let crate::parse::search::Found {
        name: name2,
        bytes: bytes2,
        ..
    } = crate::parse::search::retry_named("sub/plain-v.dtd", None, false)
        .expect("the plain candidate opens");
    assert_eq!(bytes2, b"<plain-v/>");
    assert_eq!(name2, format!("{base}/plain-v.dtd"));
    crate::parse::search::set_search_paths(Vec::new());
}

#[test]
fn no_net_exists_strips_the_two_file_prefixes() {
    let dir = scratch("nonet");
    let file = write(&dir, "here.dtd", "<!ELEMENT root EMPTY>");
    // An existing plain name → true (xmlCheckFilename answers 1).
    assert!(no_net_exists(&file));
    // A directory counts as existing TOO (the answer is 2).
    assert!(no_net_exists(&dir_str(&dir)));
    // Missing → false.
    assert!(!no_net_exists(&format!("{}/nope.dtd", dir_str(&dir))));
    // The two prefixes, matched over 17/8 BYTES case-insensitively, with the
    // Win32 remainder AFTER the whole prefix (:3822-3831).
    assert!(no_net_exists(&format!("file://localhost/{file}")));
    assert!(no_net_exists(&format!("file:///{file}")));
    assert!(no_net_exists(&format!("FILE://LOCALHOST/{file}")));
    assert!(no_net_exists(&format!("FILE:///{file}")));
    // Missing after the strip → false.
    assert!(!no_net_exists("file:///nope.dtd"));
    // A name SHORTER than a prefix never matches (xmlStrncasecmp stops at the
    // NUL) — and there is NO 6-byte `file:/` arm here, so `file:/x` is
    // checked AS GIVEN (unlike the input open) and misses.
    assert!(!no_net_exists("file:/x"));
    // An EMPTY name: stat("") fails → 0.
    assert!(!no_net_exists(""));
}

/// Install a catalog with this content for the thread, and answer its directory.
fn install(name: &str, body: &str) -> std::path::PathBuf {
    let dir = scratch(name);
    reset_default_catalog();
    let base = dir_str(&dir);
    let text = format!(
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">{}</catalog>"#,
        body.replace("BASE", &base)
    );
    assert!(load_catalog(&write(&dir, "cat.xml", &text)));
    dir
}

#[test]
fn a_catalog_that_names_itself_ends_the_search() {
    let _turn = TURN.lock_anyway();
    install("names-itself", r#"<nextCatalog catalog="cat.xml"/>"#);
    assert_eq!(catalog_resolve(None, Some("zz://e/a.xml")), None);
    // The real library overflows its stack for this one.
    install(
        "delegates-to-itself",
        r#"<delegateURI uriStartString="zz://" catalog="cat.xml"/>
           <delegateSystem systemIdStartString="zz://" catalog="cat.xml"/>"#,
    );
    assert_eq!(catalog_resolve(None, Some("zz://e/a.xml")), None);
    assert_eq!(catalog_resolve_uri("zz://e/a.xml"), None);
    reset_default_catalog();
}

#[test]
fn an_attribute_can_have_its_value_from_the_dtd() {
    let _turn = TURN.lock_anyway();
    let dir = scratch("dtd-default");
    reset_default_catalog();
    let text = r#"<!DOCTYPE catalog [<!ATTLIST uri uri CDATA "b.xml">]>
        <catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog"><uri name="zz://e/a.xml"/></catalog>"#;
    assert!(load_catalog(&write(&dir, "cat.xml", text)));
    let found = catalog_resolve_uri("zz://e/a.xml");
    assert_eq!(found, Some(format!("{}/b.xml", dir_str(&dir))));
    reset_default_catalog();
}

#[test]
fn a_catalog_reads_no_other_file() {
    let _turn = TURN.lock_anyway();
    let dir = scratch("entities");
    reset_default_catalog();
    let text = r#"<!DOCTYPE catalog [<!ENTITY % m SYSTEM "zz://e/m"> %m; <!ENTITY e SYSTEM "zz://e/e">]>
        <catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">&e;<uri name="zz://e/a.xml" uri="b.xml"/></catalog>"#;
    assert!(load_catalog(&write(&dir, "cat.xml", text)));
    let found = catalog_resolve_uri("zz://e/a.xml");
    assert_eq!(found, Some(format!("{}/b.xml", dir_str(&dir))));
    reset_default_catalog();
}

#[test]
fn a_module_of_a_dtd_is_looked_up() {
    let _turn = TURN.lock_anyway();
    let dir = install(
        "module",
        r#"<public publicId="-//P" uri="pe.mod"/><system systemId="zz://e/q.mod" uri="pe.mod"/>"#,
    );
    write(&dir, "pe.mod", r#"<!ENTITY hello "HELLO">"#);
    for id in [
        r#"PUBLIC "-//P" "zz://e/p.mod""#,
        r#"SYSTEM "zz://e/q.mod""#,
    ] {
        let text = format!("<!DOCTYPE a [<!ENTITY % m {id}> %m;]><a>&hello;</a>");
        let doc = parse_at(
            text.as_bytes(),
            Some("zz://e/a.xml"),
            crate::parse::parser::XSLT_PARSE_OPTIONS,
        )
        .unwrap();
        assert_eq!(doc.string_value(doc.root()), "HELLO");
    }
    reset_default_catalog();
}

#[test]
fn a_name_that_nonet_refuses_is_not_looked_up_again() {
    let _turn = TURN.lock_anyway();
    install(
        "refused",
        r#"<uri name="zz://e/a.xml" uri="http://e/b.xml"/><uri name="http://e/b.xml" uri="c.xml"/>"#,
    );
    let found = resolve_resource_from_catalog_nonet("zz://e/a.xml", None, true);
    assert_eq!(found.as_deref(), Some("http://e/b.xml"));
    reset_default_catalog();
}

/// The rows are those of the real program with `XML_DEBUG_CATALOG`, but for the number of the thread.
#[test]
fn every_step_is_told_when_the_variable_asks_for_it() {
    let _turn = TURN.lock_anyway();
    let dir = scratch("debug");
    let base = dir_str(&dir);
    let head = r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">"#;
    write(
        &dir,
        "next.xml",
        &format!(
            r#"{head}<uri name="u" uri="v"/><public publicId="P Q" uri="q"/><rewriteSystem systemIdStartString="r/" rewritePrefix="s/"/></catalog>"#
        ),
    );
    let first = write(
        &dir,
        "first.xml",
        &format!(
            r#"{head}<system systemId="a" uri="b"/><nextCatalog catalog="next.xml"/><delegateURI uriStartString="d" catalog="none.xml"/></catalog>"#
        ),
    );
    reset_default_catalog();
    let ((), rows) = crate::stderr::capture(|| {
        DEBUG_HERE.set(true);
        assert!(load_catalog(&first));
        catalog_resolve(None, Some("a"));
        catalog_resolve(None, Some("r/x"));
        catalog_resolve(None, Some("urn:publicid:P+Q"));
        catalog_resolve(Some("P Q"), Some("zz"));
        catalog_resolve_uri("u");
        catalog_resolve_uri("dd");
        // Other tests have files in the hash too.
        let files = XML_CATALOG_FILES.lock_anyway().clone().unwrap_or_default();
        let own = files.into_iter().filter(|(url, _)| url.contains(&base));
        tell_cleanup(own.collect(), default_catalog().take());
        DEBUG_HERE.set(false);
    });
    let rows = rows
        .replace(&format!("{base}/"), "")
        .replace(&std::process::id().to_string(), "N")
        // The hash doesn't exist yet when this test is the first one.
        .replace("first.xml not found in file hash\n", "");
    let wanted = "\
Resolve: sysID a
N Parsing catalog first.xml
first.xml added to file hash
Found system match a, using b
Resolve: sysID r/x
next.xml not found in file hash
N Parsing catalog next.xml
next.xml added to file hash
Using rewriting rule r/
Resolve: sysID urn:publicid:P+Q
System URN ID expanded to P Q
Found public match P Q
Resolve: pubID P Q sysID zz
Found public match P Q
Resolve URI u
Found URI match u
Resolve URI dd
none.xml not found in file hash
Failed to parse catalog none.xml
Catalogs cleanup
Free catalog entry a
Free catalog entry next.xml
Free catalog entry d
Free catalog entry first.xml
Free catalog entry u
Free catalog entry P Q
Free catalog entry r/
Free catalog entry next.xml
Free catalog entry
";
    assert_eq!(rows, wanted);
    reset_default_catalog();
}
