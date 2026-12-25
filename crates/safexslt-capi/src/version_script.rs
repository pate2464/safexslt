//! Test-only: the symbol version script the Linux link passes to the linker
//! (`../libxslt.syms`, next to Cargo.toml).
//!
//! The script is libxslt 1.1.45's own file (MIT), copied verbatim: it carries the
//! real library's version nodes and public symbols, and `local: *;` hides
//! everything else. These tests parse it and pin its structure, so a silent edit
//! of the exported public surface — adding, removing or moving a symbol, or
//! breaking the version chain — fails here instead of slipping into a Linux build
//! nobody checks.

use std::path::Path;

/// One `LIBXML2_x.y.z { ... }` node of a version script: its name, the node it
/// chains to (None for the first) and its `global:` symbol names in order.
#[derive(Debug, PartialEq, Eq)]
struct VersionNode {
    name: String,
    parent: Option<String>,
    symbols: Vec<String>,
}

/// Parse a GNU ld version script. `#` starts a comment to the end of the line;
/// the `global:`/`local:` markers and the `*` wildcard are structural, not
/// symbols; a symbol is `name;` and a node closes with `}`, `} ;` or `} parent;`.
fn parse(text: &str) -> Vec<VersionNode> {
    let mut nodes: Vec<VersionNode> = Vec::new();
    let mut cur: Option<VersionNode> = None;
    for raw in text.lines() {
        let line = match raw.split_once('#') {
            Some((before, _)) => before,
            None => raw,
        };
        let line = line.trim();
        if line.is_empty() || line == "global:" || line == "local:" || line == "*" || line == "*;" {
            continue;
        }
        if let Some(rest) = line.strip_prefix('}') {
            let mut node = cur.take().expect("a `}` closes an open version node");
            let parent = rest.trim().trim_end_matches(';').trim();
            node.parent = if parent.is_empty() {
                None
            } else {
                Some(parent.to_owned())
            };
            nodes.push(node);
        } else if let Some(name) = line.strip_suffix('{') {
            cur = Some(VersionNode {
                name: name.trim().to_owned(),
                parent: None,
                symbols: Vec::new(),
            });
        } else if let Some(node) = cur.as_mut() {
            node.symbols
                .push(line.trim_end_matches(';').trim().to_owned());
        }
    }
    nodes
}

/// libxslt 1.1.45's version nodes, in file order: (name, parent, symbol count).
/// The chain is linear — every node's parent is the node before it.
const LIBXSLT_1_1_45: &[(&str, Option<&str>, usize)] = &[
    ("LIBXML2_1.0.11", None, 163),
    ("LIBXML2_1.0.12", Some("LIBXML2_1.0.11"), 2),
    ("LIBXML2_1.0.13", Some("LIBXML2_1.0.12"), 2),
    ("LIBXML2_1.0.16", Some("LIBXML2_1.0.13"), 1),
    ("LIBXML2_1.0.17", Some("LIBXML2_1.0.16"), 1),
    ("LIBXML2_1.0.18", Some("LIBXML2_1.0.17"), 2),
    ("LIBXML2_1.0.22", Some("LIBXML2_1.0.18"), 15),
    ("LIBXML2_1.0.24", Some("LIBXML2_1.0.22"), 18),
    ("LIBXML2_1.0.30", Some("LIBXML2_1.0.24"), 4),
    ("LIBXML2_1.0.32", Some("LIBXML2_1.0.30"), 2),
    ("LIBXML2_1.0.33", Some("LIBXML2_1.0.32"), 1),
    ("LIBXML2_1.1.0", Some("LIBXML2_1.0.33"), 2),
    ("LIBXML2_1.1.1", Some("LIBXML2_1.1.0"), 2),
    ("LIBXML2_1.1.2", Some("LIBXML2_1.1.1"), 1),
    ("LIBXML2_1.1.3", Some("LIBXML2_1.1.2"), 6),
    ("LIBXML2_1.1.5", Some("LIBXML2_1.1.3"), 1),
    ("LIBXML2_1.1.7", Some("LIBXML2_1.1.5"), 1),
    ("LIBXML2_1.1.9", Some("LIBXML2_1.1.7"), 2),
    ("LIBXML2_1.1.18", Some("LIBXML2_1.1.9"), 7),
    ("LIBXML2_1.1.20", Some("LIBXML2_1.1.18"), 2),
    ("LIBXML2_1.1.23", Some("LIBXML2_1.1.20"), 1),
    ("LIBXML2_1.1.24", Some("LIBXML2_1.1.23"), 1),
    ("LIBXML2_1.1.25", Some("LIBXML2_1.1.24"), 5),
    ("LIBXML2_1.1.26", Some("LIBXML2_1.1.25"), 1),
    ("LIBXML2_1.1.27", Some("LIBXML2_1.1.26"), 2),
    ("LIBXML2_1.1.30", Some("LIBXML2_1.1.27"), 2),
    ("LIBXML2_1.1.34", Some("LIBXML2_1.1.30"), 2),
];

fn read_syms() -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("libxslt.syms"))
        .expect("libxslt.syms sits next to Cargo.toml")
}

#[test]
fn version_script_pins_libxslt_1_1_45s_public_surface() {
    let nodes = parse(&read_syms());
    assert_eq!(nodes.len(), LIBXSLT_1_1_45.len(), "one node per version");
    let total: usize = LIBXSLT_1_1_45.iter().map(|(_, _, n)| n).sum();
    assert_eq!(total, 249, "the real library exports 249 versioned symbols");
    for (node, (name, parent, count)) in nodes.iter().zip(LIBXSLT_1_1_45) {
        assert_eq!(&node.name, name);
        assert_eq!(
            node.parent.as_deref(),
            *parent,
            "version chain at {}",
            node.name
        );
        assert_eq!(node.symbols.len(), *count, "symbol count in {}", node.name);
    }
}

#[test]
fn version_script_hides_every_symbol_not_listed() {
    // `local: *;` in the FIRST node: everything the script does not name becomes
    // local, so no internal symbol leaks into the dynamic symbol table.
    let text = read_syms();
    assert_eq!(text.lines().filter(|l| l.trim() == "local:").count(), 1);
    assert_eq!(text.lines().filter(|l| l.trim() == "*;").count(), 1);
    // the wildcard sits inside the first node, before the second one opens
    let first_close = text
        .lines()
        .position(|l| l.trim_start().starts_with('}'))
        .expect("the script closes its first node");
    let star = text
        .lines()
        .position(|l| l.trim() == "*;")
        .expect("the wildcard");
    assert!(star < first_close, "`local: *;` belongs to the first node");
}

#[test]
fn every_listed_symbol_is_an_xslt_public_name() {
    // The real library's surface is exactly its xslt*/xsl* names: no libxml2 name
    // and no internal may appear in the script.
    for node in parse(&read_syms()) {
        for sym in &node.symbols {
            assert!(
                sym.starts_with("xslt") || sym.starts_with("xsl"),
                "{sym} in {} is not an xslt public name",
                node.name
            );
        }
    }
}

#[test]
fn host_referenced_symbols_sit_in_their_version() {
    // Spot checks of the versions real hosts reference (PHP's ext/xsl and the
    // Python bindings call these by name; a host built against versioned symbols
    // resolves them only if ours carries the same version node).
    let nodes = parse(&read_syms());
    let in_version = |version: &str, symbol: &str| {
        nodes
            .iter()
            .find(|n| n.name == version)
            .expect(version)
            .symbols
            .iter()
            .any(|s| s == symbol)
    };
    assert!(in_version("LIBXML2_1.0.11", "xsltApplyStylesheet"));
    assert!(in_version("LIBXML2_1.0.22", "xsltEvalXPathStringNs"));
    assert!(in_version("LIBXML2_1.0.24", "xsltSetCtxtSortFunc"));
    assert!(in_version("LIBXML2_1.1.18", "xsltRegisterLocalRVT"));
    assert!(in_version("LIBXML2_1.1.25", "xsltInitGlobals"));
    assert!(in_version("LIBXML2_1.1.26", "xsltProcessOneNode"));
    assert!(in_version("LIBXML2_1.1.27", "xsltXPathCompileFlags"));
    assert!(in_version("LIBXML2_1.1.34", "xsltCompMatchClearCache"));
    // the negative: a name the real library never exported (the script comments it
    // out or omits it entirely) stays out of EVERY version node
    assert!(
        nodes
            .iter()
            .all(|n| !n.symbols.iter().any(|s| s == "xsltSetCtxtLocaleHandlers"))
    );
}

/// Exports of ours that `libxslt.syms` doesn't have.
const NOT_IN_SYMS: &[&str] = &[
    // The real Windows DLL exports them (`XSLTPUBFUN` in xsltutils.h), the Linux script forgot them.
    "xsltGetUTF8CharZ",
    "xsltSetCtxtLocaleHandlers",
    // Declared in the headers, but compiled only with XSLT_REFACTORED, which no release build sets.
    "xsltParseAnyXSLTElem",
    "xsltParseSequenceConstructor",
    "xsltPointerListAddSize",
    "xsltPointerListClear",
    "xsltPointerListCreate",
    "xsltPointerListFree",
    "xsltRestoreDocumentNamespaces",
    "xsltStyleStylesheetLevelGetExtData",
];

/// The names behind each `#[unsafe(no_mangle)]` of the export files. (Those in
/// `sourceflags.rs` exist on macOS only, where the real library hides nothing.)
fn exported_names() -> Vec<String> {
    let mut names = Vec::new();
    for source in [include_str!("exports.rs"), include_str!("exports/tail.rs")] {
        for item in source.split("#[unsafe(no_mangle)]").skip(1) {
            let words = item
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .filter(|word| !word.is_empty());
            let name = words
                .skip_while(|word| !["fn", "static"].contains(word))
                .find(|word| !["fn", "static", "mut"].contains(word));
            names.push(name.expect("an item follows the attribute").to_owned());
        }
    }
    names.sort();
    names
}

/// The other list in libxslt's sources, `win32/libxslt/libxslt.def`, belongs to an old build system: it has 123
/// names, lacks half of what the DLL exports today and names one function that is gone.
#[test]
fn the_exports_are_the_ones_of_the_version_script() {
    let mut expected: Vec<String> = parse(&read_syms())
        .into_iter()
        .flat_map(|node| node.symbols)
        .collect();
    expected.extend(NOT_IN_SYMS.iter().map(|name| (*name).to_owned()));
    expected.sort();
    let ours = exported_names();
    let missing: Vec<_> = expected.iter().filter(|n| !ours.contains(n)).collect();
    let unknown: Vec<_> = ours.iter().filter(|n| !expected.contains(n)).collect();
    assert!(
        missing.is_empty() && unknown.is_empty(),
        "missing: {missing:?}, unknown: {unknown:?}"
    );
    assert_eq!(ours.len(), expected.len(), "a name comes twice");
}
