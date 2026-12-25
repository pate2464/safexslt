// The macOS `.dylib` exported-symbol list, generated from the same data as the
// Linux version script (`libxslt.syms`).
//
// On Linux the linker reads `libxslt.syms` and its `local: *;` hides every symbol
// the script does not name, so the `.so` exports exactly the real library's public
// surface. macOS has no version script, so `build.rs` writes the same public names —
// in Mach-O form, each with the leading `_` ld64 matches on (see the function doc) —
// to a file and passes `-exported_symbols_list`; the `.dylib` then exports the same
// surface and none of the crate's internals. The function is pure (no environment,
// no I/O) so the unit tests below pin the list; the build script includes this file,
// so the names it writes and the names the tests pin cannot drift apart. Regular
// comments (not an inner-doc header) because the build script includes this file
// after its own items.

/// The names the real macOS library exports although `libxslt.syms` lacks them.
///
/// Linux and Windows builds hide them behind an export list; the macOS build has
/// none, so its library shows them and a program there may import them.
const MACOS_ONLY: [&str; 5] = [
    "xsltGetSourceNodeFlags",
    "xsltSetSourceNodeFlags",
    "xsltClearSourceNodeFlags",
    "xsltGetPSVIPtr",
    "xsltCleanupSourceDoc",
];

/// The symbol names the macOS `.dylib` exports: the public ones in `libxslt.syms`
/// order, then [`MACOS_ONLY`], in Mach-O form (each name carries the leading `_` that C symbols have).
///
/// `syms_text` is the contents of `libxslt.syms` — libxslt 1.1.45's own version
/// script (MIT), the same file the Linux link hands to the linker. Each `global:`
/// symbol of every version node is returned in file order; the version-node lines,
/// the `global:`/`local:` markers, the `*` wildcard and `#` comments are structural
/// and are skipped. The result is the real library's public surface — the 249
/// names the Linux `.so` exposes through the version script (pinned by
/// `version_script.rs`) and the five only macOS shows — so a host that imports a public name resolves against ours
/// and no internal name leaks into the dynamic symbol table.
///
/// Each name is prefixed with `_` because that is the form ld64 matches on. Its
/// `-exported_symbols_list` is read verbatim into a set (`loadExportFile` ->
/// `SetWithWildcards::insert`, ld64 `src/ld/Options.cpp`) and matched by an exact
/// lookup with no name normalization (`shouldExport` -> `contains`, Options.cpp:673
/// / :1371). The linker calls it with the atom's own name (`Resolver.cpp:769` and
/// :2116 demote every global the list does not name), and a C function's atom name
/// in Mach-O carries the leading underscore (the symbol table and dyld both see
/// `_xsltApplyStylesheet`). Apple's own test confirms the convention: its exp file
/// lists `_func_global1` for the C function `func_global1` (ld64
/// `unit-tests/test-cases/exported_symbols_list-hidden/test.exp`). A bare-name list
/// would match nothing and the `.dylib` would export nothing.
pub fn macos_exported_symbols(syms_text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for raw in syms_text.lines() {
        let line = match raw.split_once('#') {
            Some((before, _)) => before,
            None => raw,
        };
        let line = line.trim();
        if line.is_empty()
            || line == "global:"
            || line == "local:"
            || line == "*"
            || line == "*;"
            || line.starts_with('}')
            || line.ends_with('{')
        {
            continue;
        }
        names.push(format!("_{}", line.trim_end_matches(';').trim()));
    }
    names.extend(MACOS_ONLY.iter().map(|name| format!("_{name}")));
    names
}

#[cfg(test)]
mod tests {
    use super::{MACOS_ONLY, macos_exported_symbols};

    fn read_syms() -> String {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("libxslt.syms"),
        )
        .expect("libxslt.syms sits next to Cargo.toml")
    }

    #[test]
    fn macos_export_list_is_the_linux_surface_plus_the_macos_only_names() {
        // The 249 names the Linux version script exposes (version_script.rs pins
        // that total and the linear version chain) and the five that no export list
        // hides on macOS, in Mach-O form (each carries the leading `_` ld64 matches on).
        let names = macos_exported_symbols(&read_syms());
        assert_eq!(
            names.len(),
            249 + MACOS_ONLY.len(),
            "the real macOS library exports 254 symbols"
        );
        for name in &names {
            assert!(
                name.starts_with('_'),
                "{name} must carry the Mach-O underscore"
            );
        }
    }

    #[test]
    fn macos_export_list_has_no_duplicates_and_only_public_names() {
        let names = macos_exported_symbols(&read_syms());
        let mut sorted = names.clone();
        sorted.sort();
        let dups = sorted.windows(2).filter(|w| w[0] == w[1]).count();
        assert_eq!(dups, 0, "a symbol may not be exported twice");
        for name in &names {
            let bare = name.strip_prefix('_').unwrap_or(name);
            assert!(
                bare.starts_with("xslt") || bare.starts_with("xsl"),
                "{name} is not a libxslt public name"
            );
        }
    }

    #[test]
    fn the_macos_only_names_are_absent_from_the_version_script() {
        // A name in both places would be listed twice; one that libxslt adds to its
        // script later belongs there and must leave the constant.
        let syms = read_syms();
        for name in MACOS_ONLY {
            assert!(!syms.contains(name), "{name} is in libxslt.syms now");
        }
    }

    #[test]
    fn macos_export_list_hides_the_internal_names() {
        // The crate exports names beyond the real library's surface (the
        // "requires switch REFACTORED" ones the script comments out plus the
        // locale/UTF-8 extras); on Linux `local: *;` hides them and the macOS
        // list hides them too. The list is Mach-O form, so an internal name would
        // appear as `_` + the bare name; neither form may be present.
        let names = macos_exported_symbols(&read_syms());
        for internal in [
            "xsltStyleStylesheetLevelGetExtData",
            "xsltSetCtxtLocaleHandlers",
            "xsltGetUTF8CharZ",
            "xsltParseAnyXSLTElem",
            "xsltParseSequenceConstructor",
            "xsltRestoreDocumentNamespaces",
            "xsltPointerListCreate",
            "xsltPointerListFree",
            "xsltPointerListClear",
            "xsltPointerListAddSize",
        ] {
            assert!(
                !names
                    .iter()
                    .any(|n| n.as_str() == internal || n.as_str() == format!("_{internal}")),
                "{internal} must stay hidden from the macOS export list"
            );
        }
    }

    #[test]
    fn macos_export_list_keeps_the_symbols_hosts_reference() {
        // Spot checks of the names real hosts import (PHP's ext/xsl and the
        // Python bindings call these); each must be exported, in Mach-O form.
        let names = macos_exported_symbols(&read_syms());
        for host in [
            "xsltApplyStylesheet",
            "xsltEvalXPathStringNs",
            "xsltInitGlobals",
            "xsltProcessOneNode",
            "xsltCompMatchClearCache",
            "xsltSetCtxtSortFunc",
        ] {
            assert!(
                names.iter().any(|n| n.as_str() == format!("_{host}")),
                "{host} must be exported"
            );
        }
    }
}
