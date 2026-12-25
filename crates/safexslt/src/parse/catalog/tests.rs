//! Unit tests of `catalog.rs` and its modules.

mod general;
mod global;
mod sgml;
mod xml;

use super::*;

/// A fresh scratch directory (the shape search.rs's tests use).
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("safexslt_m30exa2a_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The scratch dir as a SLASH path — what `xmlLoadCatalogs` hands to
/// `xmlLoadCatalog` on Win32 (:3247-3254 turns '\' into '/'), so the base
/// strings below are URI-valid.
fn dir_str(dir: &std::path::Path) -> String {
    dir.to_string_lossy().replace('\\', "/")
}

fn write(dir: &std::path::Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    dir_str(dir) + "/" + name
}

// -----------------------------------------------------------------------
// The fetch side. Every test uses its OWN scratch
// directory, so the global file hash (:183) keys never collide between
// the parallel tests.
// -----------------------------------------------------------------------

/// The deferred/sub-catalog entry shape `xmlLoadACatalog` records
/// (:2709-2710): type CATALOG, the default prefer, url = the file path.
fn catalog_entry(url: &str) -> CatalogEntry {
    new_catalog_entry(
        CatalogEntryType::Catalog,
        None,
        None,
        Some(url.to_string()),
        CatalogPrefer::Public,
    )
}

/// A minimal valid sub-catalog: two entries.
fn sub_catalog(dir: &std::path::Path) -> String {
    write(
        dir,
        "sub.xml",
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <system systemId="a.dtd" uri="local-a.dtd"/>
  <public publicId="-//Example//DTD Foo//EN" uri="foo.dtd"/>
</catalog>
"#,
    )
}

// -----------------------------------------------------------------------
// The OASIS resolve algorithm: the external-identifier
// pair. Every test uses its OWN scratch dir so the global file hash keys
// never collide between the parallel tests.
// -----------------------------------------------------------------------

/// Load an XML catalog file into the deferred-entry shape `xmlLoadACatalog`
/// records for a '<' file (one CATALOG entry, parsed at resolve time).
fn xml_catalog(dir: &std::path::Path, name: &str, body: &str) -> Catalog {
    let cat = write(dir, name, body);
    load_a_catalog(&cat).unwrap()
}
