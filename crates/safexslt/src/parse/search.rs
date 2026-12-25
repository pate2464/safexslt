//! xsltproc's `--path` resource search paths.
//!
//! libxslt installs ONE external-entity loader for the whole run
//! (xsltproc.c:552-553, `xmlSetExternalEntityLoader(xsltprocExternalEntityLoader)`
//! right after `xsltNewSecurityPrefs`), and libxml2 routes EVERY load through it:
//! `xmlReadFile` → `xmlCreateURLParserCtxt` → `xmlLoadExternalEntity`
//! (parser.c:13694/:15058), `htmlReadFile` → `htmlCreateFileParserCtxt`
//! (HTMLparser.c:6507), `xsl:import`/`xsl:include` (imports.c), `document()`
//! (documents.c), an XInclude href (xinclude.c) and an external DTD subset or
//! entity (parser.c:13610/:13623). So the flag is not one road — it is the
//! loader every road calls.
//!
//! What the loader does with the paths (xsltproc.c:127-198):
//!
//! 1. try the default loader on the URL itself — when that succeeds the answer
//!    is the file, and the search paths are never consulted;
//! 2. otherwise, for every path in order, build `paths[i] + "/" + lastsegment` and try THAT, where
//!    `lastsegment` is everything after the LAST `'/'` of the URL (:137-143 — the directory part of
//!    the URL is DROPPED: `document('sub/missing.xml')` under `--path res` loads `res/missing.xml`,
//!    not `res/sub/missing.xml`);
//! 3. when nothing loads, report `failed to load external entity` and return
//!    NULL (the message is stderr-only, and the sax `warning` slot is nulled
//!    during the attempts so the default loader does not print its own).
//!
//! The C keeps the list in process globals (`paths[]` / `nbpaths`, :89-90) that
//! `parsePath` (:99-123) APPENDS to as each `--path` flag is seen, so several
//! flags accumulate and the 65th is refused with "MAX_PATHS reached". This
//! module keeps the same list in a THREAD-local: the loader is a process-wide
//! hook, and threading a `&[String]` through the nine load sites would change
//! every signature in the crate for a value that is identical for the whole run. One process per
//! run, one thread per test — the C's global and ours
//! are visible to exactly the same code.
//!
//! ONE caveat the C does not have: our engine runs the transform on a
//! `TRANSFORM_STACK` worker thread (`crate::run_on_deep_stack`), where the
//! thread-local starts EMPTY, so that function captures the list on the calling
//! thread and installs it in the worker. Without it every load inside the
//! transform would skip the retry.

use std::cell::RefCell;

/// `MAX_PATHS` (xsltproc.c:77): the 65th path is refused.
pub const MAX_PATHS: usize = 64;

/// `PATH_SEPARATOR` (xsltproc.c:78-82): `;` on Windows, `:` everywhere else.
const PATH_SEPARATOR: u8 = if cfg!(windows) { b';' } else { b':' };

thread_local! {
    /// The `paths[]` array the C fills (:89-90). Empty unless the CLI installed
    /// a `--path`, so every other caller — and every unit test — sees the
    /// no-search-path shape.
    static PATHS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// `parsePath` (xsltproc.c:99-123): split `arg` on runs of `' '` and
/// [`PATH_SEPARATOR`], dropping the empty pieces, and APPEND the pieces to
/// `into` — a later `--path` flag adds to the earlier ones, it does not replace
/// them. Once the array holds [`MAX_PATHS`] entries the C prints
/// "MAX_PATHS reached: too many paths" and STOPS (:106-109); the pieces after
/// that are dropped, exactly as here.
pub fn parse_path(arg: &str, into: &mut Vec<String>) {
    let bytes = arg.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if into.len() >= MAX_PATHS {
            crate::stderr::line(format_args!("MAX_PATHS reached: too many paths"));
            return;
        }
        // :111-113 — skip the separators.
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == PATH_SEPARATOR) {
            i += 1;
        }
        let start = i;
        // :114-115 — the piece itself.
        while i < bytes.len() && bytes[i] != b' ' && bytes[i] != PATH_SEPARATOR {
            i += 1;
        }
        if i != start {
            // :116-120 — a non-empty piece; `path = cur` only inside this arm,
            // which is why an all-separator tail ends the loop instead of
            // spinning (the C's `*path` is then NUL too).
            into.push(arg[start..i].to_string());
        }
    }
}

/// Install the list the loader searches — xsltproc.c:552-553 does the equivalent
/// once, before the option loop, and `parsePath` fills the array as the flags are
/// read. Called by the CLI before the first document is read.
pub fn set_search_paths(paths: Vec<String>) {
    PATHS.with(|slot| *slot.borrow_mut() = paths);
}

/// The paths in force — [`crate::run_on_deep_stack`] captures them here to hand
/// to its worker thread, and the tests read them back.
pub fn search_paths() -> Vec<String> {
    PATHS.with(|slot| slot.borrow().clone())
}

/// `xsltprocExternalEntityLoader`'s retry arm (xsltproc.c:165-189): try
/// `paths[i] + "/" + lastsegment(url)` for every path, in order, and return the
/// first one that opens. `None` when no path was given or none of them loads —
/// the same shape as the C returning NULL after the warning.
///
/// Each candidate goes to the default loader, not to a bare open, so the catalogs are asked about it
/// as well, with the same `id` and the road's `nonet`.
pub fn retry_named(url: &str, id: Option<&str>, nonet: bool) -> Option<Found> {
    PATHS.with(|slot| {
        let paths = slot.borrow();
        if paths.is_empty() {
            return None;
        }
        let last = last_segment(url);
        for path in paths.iter() {
            // :168-170: a plain concatenation, so a path keeps its own shape ("res/" gives
            // "res//name").
            let candidate = format!("{path}/{last}");
            let name =
                crate::parse::catalog::resolve_resource_from_catalog_nonet(&candidate, id, nonet)
                    .unwrap_or_else(|| candidate.clone());
            if let Some(bytes) = crate::parse::parser::read_local(&name) {
                return Some(Found {
                    candidate,
                    name,
                    bytes,
                });
            }
        }
        None
    })
}

/// A file that a `--path` had.
pub struct Found {
    /// The path and the last part of the URL, which `--load-trace` shows.
    pub candidate: String,
    /// The name of the file that was opened, which becomes the document's URL (SAX2.c:1007): the
    /// candidate, unless the catalogs know something else for it.
    pub name: String,
    /// What is in the file.
    pub bytes: Vec<u8>,
}

/// The part of `url` after its LAST `'/'` (:134-143) — the whole URL when there
/// is none. Only `'/'` counts, because that is all the C scans for.
///
/// The C's loader is handed the CANONIC path (xmlIO.c:4001-4015), and on Windows a name
/// `xmlParseURI` rejects has its backslashes turned into '/' first (uri-2.11.9.c:2471+), so
/// `sub\in.xml` gives the judge the segment `in.xml`. The CLI's positional road now hands [`retry_named`]
/// the canonical url it already builds (`load_external_entity_url`), so the segment comes from the
/// CONVERTED name.
pub fn last_segment(url: &str) -> &str {
    match url.rfind('/') {
        Some(i) => &url[i + 1..],
        None => url,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh scratch directory (the same shape parser.rs's tests use).
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("safexslt_m30e6_{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_path_splits_on_spaces_and_the_separator() {
        let mut paths = Vec::new();
        parse_path("/a /b", &mut paths);
        assert_eq!(paths, vec!["/a".to_string(), "/b".to_string()]);
        let mut paths = Vec::new();
        // The separator is platform-shaped (:78-82).
        let sep = if cfg!(windows) { ';' } else { ':' };
        parse_path(&format!("/a{sep}/b"), &mut paths);
        assert_eq!(paths, vec!["/a".to_string(), "/b".to_string()]);
    }

    #[test]
    fn parse_path_drops_empty_pieces_and_accumulates() {
        let mut paths = Vec::new();
        parse_path("  /a   /b  ", &mut paths);
        parse_path("/c", &mut paths);
        // A later flag APPENDS (:117-119 writes paths[nbpaths++]).
        assert_eq!(
            paths,
            vec!["/a".to_string(), "/b".to_string(), "/c".to_string()]
        );
        let mut paths = Vec::new();
        parse_path("", &mut paths);
        parse_path(&format!("{}{}{}", ' ', ' ', ' '), &mut paths);
        assert!(paths.is_empty());
    }

    #[test]
    fn parse_path_stops_at_max_paths() {
        let mut paths: Vec<String> = (0..MAX_PATHS).map(|i| format!("/p{i}")).collect();
        // :106-109 — the array is already full, so nothing is added.
        parse_path("/more", &mut paths);
        assert_eq!(paths.len(), MAX_PATHS);
    }

    #[test]
    fn last_segment_keeps_only_the_tail_after_the_last_slash() {
        assert_eq!(last_segment("missing.xml"), "missing.xml");
        assert_eq!(last_segment("sub/missing.xml"), "missing.xml");
        assert_eq!(last_segment("a/b/c.xml"), "c.xml");
        assert_eq!(last_segment("sub/"), "");
        // A backslash is NOT a separator here (:139 tests '/').
        assert_eq!(last_segment("sub\\inc.xsl"), "sub\\inc.xsl");
    }

    #[test]
    fn retry_is_a_nothing_without_paths() {
        set_search_paths(Vec::new());
        assert!(retry_named("no_such_m30e6.xml", None, false).is_none());
        assert!(search_paths().is_empty());
    }

    #[test]
    fn retry_tries_every_path_in_order() {
        let dir = scratch("retry");
        std::fs::create_dir_all(dir.join("one")).unwrap();
        std::fs::create_dir_all(dir.join("two")).unwrap();
        std::fs::write(dir.join("one").join("res.xml"), b"<one/>").unwrap();
        std::fs::write(dir.join("two").join("res.xml"), b"<two/>").unwrap();
        let res = dir.join("one");
        let res2 = dir.join("two");
        set_search_paths(vec![
            res.to_string_lossy().into_owned(),
            res2.to_string_lossy().into_owned(),
        ]);
        // The FIRST path that loads wins (:165's loop order).
        assert_eq!(
            retry_named("sub/res.xml", None, false)
                .map(|f| f.bytes)
                .as_deref(),
            Some(&b"<one/>"[..])
        );
        set_search_paths(vec![res2.to_string_lossy().into_owned()]);
        assert_eq!(
            retry_named("sub/res.xml", None, false)
                .map(|f| f.bytes)
                .as_deref(),
            Some(&b"<two/>"[..])
        );
        set_search_paths(Vec::new());
    }

    #[test]
    fn retry_builds_the_candidate_without_resolving_it() {
        let dir = scratch("cand");
        std::fs::create_dir_all(dir.join("res")).unwrap();
        std::fs::write(dir.join("res").join("r.xml"), b"<r/>").unwrap();
        // A trailing separator gives "res//r.xml", which still opens.
        let res = format!("{}/", dir.join("res").to_string_lossy());
        set_search_paths(vec![res.clone()]);
        assert_eq!(
            retry_named("a/b/r.xml", None, false)
                .map(|f| f.bytes)
                .as_deref(),
            Some(&b"<r/>"[..])
        );
        // The NAME the bytes came from is the candidate, and that is
        // what xinclude.c:1384-1387 stamps the document with. Road (v) hooks the
        // candidate, but with no catalog the hook's answer IS the candidate, so
        // the stamped name is unchanged.
        let Found { name, bytes, .. } =
            retry_named("a/b/r.xml", None, false).expect("the candidate opens");
        // `res` already ends with '/', so the candidate carries TWO slashes.
        assert_eq!(name, format!("{res}/r.xml"));
        assert_eq!(bytes, b"<r/>");
        set_search_paths(Vec::new());
    }
}
