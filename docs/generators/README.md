# The scripts behind the generated tables

Some Rust files are tables that a script wrote. The scripts are kept here so that everybody can see where the data comes from: from
libxml2's own source (MIT licence), or from feeding every character through the real xsltproc and recording what it answered. None of it
was copied from an iconv or a C library's charmap.

They ran once, in a scratch folder (`.probe/...` in their text), and are not part of the build. To run one again, put it into such a
folder and correct the paths at its top.

| Folder | Writes |
|---|---|
| `charsets/` | `charset_tables.rs`, `wide_tables.rs`, `byte_tables.rs` and `multi_tables/` in `crates/safexslt/src/parse/` |
| `cp932/` | `crates/safexslt/src/parse/cp932_ext.rs` |
| `html_tables/` | `crates/safexslt/src/parse/html/tables.rs` |
| `iso8859/` | `crates/safexslt/src/parse/iso_tables.rs` |
| `jis/` | `crates/safexslt/src/parse/jis_tables.rs` |
| `sjis/` | `crates/safexslt/src/parse/sjis.rs` |
| `collation/` | `crates/safexslt/src/collate/windows.rs`; runs from the root as it is |
| `capi_structs/` | the structs in `crates/safexslt-capi/src/libxslt.rs`, extended by hand since |
