//! Tests: security.

use super::*;

/// parser.c:9591-9622 runs BEFORE :9629-9634, and both run at the SAME
/// offset — probe T3 (`<p:r a:b="1"></c>`) answers the ATTRIBUTE block first,
/// then the element's, with the caret at the SAME column 12. Probe P1 pins
/// that the blanks in front of the `>` are already eaten (T7's column 13).
#[test]
fn the_attribute_check_precedes_the_element_check_at_one_offset() {
    let (code, rows) = ns_block("<p:r a:b=\"1\"></c>\n");
    assert_eq!(code, "TAG_NAME_MISMATCH");
    assert_eq!(
        rows,
        vec![
            "namespace error : Namespace prefix a for b on r is not defined".to_string(),
            "<p:r a:b=\"1\"></c>".to_string(),
            "            ^".to_string(),
            "namespace error : Namespace prefix p on r is not defined".to_string(),
            "<p:r a:b=\"1\"></c>".to_string(),
            "            ^".to_string(),
            "Entity: line 1: parser error : Opening and ending tag mismatch: r line 1 and c"
                .to_string(),
            "<p:r a:b=\"1\"></c>".to_string(),
            "                 ^".to_string(),
        ]
    );
}

/// The C's `>` check comes BEFORE the name compare
/// (parser.c:9432-9437), so a mismatch that also lacks its `>` answers
/// `expected '>'` first (probe B7 `<r><a></b </r>`).
///
/// And the check does NOT abort: `xmlParseEndTag2` falls
/// THROUGH to the compare, so the shape answers BOTH blocks at the SAME
/// column. The old assertion pinned it as a plain `Error::Xml`
/// because the diag was one slot and the site returned early; it is now a
/// two-block [`Error::XmlBlock`] whose code is still the first raise.
#[test]
fn the_gt_check_precedes_the_name_compare() {
    let block = |s: &str| match parse(s.as_bytes()) {
        Err(Error::XmlBlock(code, rows)) => (code, rows),
        other => panic!("expected XmlBlock, got {other:?} for {s:?}"),
    };
    // R3 — `expected '>'` at column 10 (no `NEXT1` on that road), then the
    // mismatch at the SAME column.
    let (code, rows) = block("<r><a></b </r>");
    assert_eq!(code, "GT_REQUIRED");
    assert_eq!(
        rows,
        vec![
            "Entity: line 1: parser error : expected '>'".to_string(),
            "<r><a></b </r>".to_string(),
            "          ^".to_string(),
            "Entity: line 1: parser error : Opening and ending tag mismatch: a line 1 and b"
                .to_string(),
            "<r><a></b </r>".to_string(),
            "          ^".to_string(),
        ]
    );
    // and the blanks before the `>` do NOT move the caret.
    for s in ["<r><a></b ></r>", "<r><a></b\t ></r>"] {
        match parse(s.as_bytes()) {
            Err(Error::XmlBlock(code, _)) => assert_eq!(code, "TAG_NAME_MISMATCH"),
            other => panic!("expected XmlBlock, got {other:?} for {s:?}"),
        }
    }
}

#[test]
fn write_target_sees_the_unescaped_path() {
    // uri-2.11.9.c:610/656/698/740 — the parser decodes every component, so the walk sees the
    // decoded path. Probed: the oracle CREATES "dir" for `-o "dir%2Fout.xml"` and writes
    // `dir/out.xml`.
    assert_eq!(write_target("dir%2Fout.xml").unwrap(), "dir/out.xml");
    assert_eq!(write_target("a%20b%2Fc.xml").unwrap(), "a b/c.xml");
    // A `file:` name decodes after the scheme and the authority are gone.
    assert_eq!(write_target("file:/x%20y/o.xml").unwrap(), "/x y/o.xml");
    // The drive-slash test (:371-376) reads `uri->path` too, so an escape
    // that DECODES to "/C:" drops the slash. The name must still PARSE: a
    // scheme-less reference's first segment may not carry a ':'
    // (uri.c's path-noscheme), so the slash leads.
    if cfg!(windows) {
        assert_eq!(write_target("/%43:/x/o.xml").unwrap(), "C:/x/o.xml");
    } else {
        assert_eq!(write_target("/%43:/x/o.xml").unwrap(), "/C:/x/o.xml");
    }
    // A name that does NOT parse keeps the whole string VERBATIM (:357-366 —
    // the C dups the URL past the parser), so its escapes stay.
    assert_eq!(write_target("a b%2Fc.xml").unwrap(), "a b%2Fc.xml");
}

#[test]
fn write_target_strips_the_authority() {
    // A scheme-less "//" name parses an AUTHORITY (uri-2.11.9.c: 822-827), so the scan sees the
    // PATH that follows it, NOT the whole string. Probed: the oracle proceeds to the open for these
    // (rc 9 + two `I/O error` lines), where the old code mkdir'd the drive-root "host", failed, and
    // SILENTLY SKIPPED (rc 0).
    assert_eq!(write_target("//host/p").unwrap(), "/p");
    assert_eq!(write_target("//h:80/p").unwrap(), "/p");
    assert_eq!(write_target("//uA@h/p").unwrap(), "/p");
    // The query and fragment are separate components (:842-851) and never
    // reach the scan.
    assert_eq!(write_target("//host/p?q").unwrap(), "/p");
    assert_eq!(write_target("//host/p#f").unwrap(), "/p");
    // An EMPTY host leaves the path as the whole rest (server NULL, :495-500):
    // "////h/p" is what xmlSaveUri answers for the server "//h" (re-emitted
    // verbatim, :1166-1176), and it scans "//h/p" — whose mkdir fails, so the
    // element is silently skipped (the oracle is silent there, rc 0).
    assert_eq!(write_target("////h/p").unwrap(), "//h/p");
    // The drive root EXISTS, so the default block answers 1 and nothing is
    // created; the empty-host name answers -1 (the failed mkdir).
    let sec = SecurityPrefs::default();
    assert_eq!(check_write(&sec, "//host/p"), 1);
    assert_eq!(check_write(&sec, "////h/p"), -1);
}

#[test]
fn create_write_dirs_builds_the_whole_chain() {
    // security.c:328-330 — every missing directory along the name is created, top down. Probed:
    // xsltproc leaves a/b/c behind for `href="a/b/c/d.xml"`.
    let dir = scratch("m30b_chain");
    let target = dir.join("a").join("b").join("c").join("d.xml");
    assert!(create_write_dirs(&target.to_string_lossy()));
    assert!(target.parent().unwrap().is_dir());
    // A name with NO separator only reaches the cwd, which exists (:311-312).
    assert!(create_write_dirs("plain.xml"));
    assert!(!dir.join("plain.xml").exists());
    // An existing directory is left alone (:311-312 — stat succeeds).
    std::fs::create_dir_all(dir.join("keep")).unwrap();
    let keep = dir.join("keep").join("o.xml");
    assert!(create_write_dirs(&keep.to_string_lossy()));
    assert!(!keep.exists());
    // A FILE where the directory would go is NOT turned into one: the C's
    // `xsltCheckFilename` returns 1, the mkdir is skipped and the run goes
    // on to an open that fails on its own.
    let afile = dir.join("afile.txt");
    std::fs::write(&afile, b"x").unwrap();
    let blocked = format!(
        "{}/afile.txt/o.xml",
        dir.to_string_lossy().replace('\\', "/")
    );
    assert!(create_write_dirs(&blocked));
    assert!(afile.is_file());
    assert!(!dir.join("afile.txt").join("o.xml").exists());
}

#[test]
fn nowrite_refuses_the_file_and_creates_nothing() {
    // security.c:296-306 — the WRITE_FILE check fires on the name ITSELF,
    // before any directory work: nothing is created, the answer is 0.
    let dir = scratch("m30e5_nowrite");
    let sec = SecurityPrefs {
        write_file: SecCheck::Forbid,
        create_dir: SecCheck::Forbid,
        write_network: SecCheck::Forbid,
    };
    let target = dir.join("sub").join("o.xml");
    assert_eq!(check_write(&sec, &target.to_string_lossy()), 0);
    assert!(!dir.join("sub").exists());
    // The NETWORK arm (:389-401) refuses too : `--nowrite -o C:/.../out.xml` printed "File write
    // for ... refused".
    assert_eq!(check_write(&sec, "http://h/o.xml"), 0);
    assert_eq!(check_write(&sec, "C:/x/o.xml"), 0);
}

#[test]
fn the_network_arm_refusal_answer() {
    // security.c:392-401 — WRITE_NETWORK is asked with the RAW URL (:394) and its 0 is the refusal
    // :396-397 LOGS ("File write for %s refused", the RAW name) before returning 0 (:399); a NULL
    // callback (:393) or any answer that is not 0 (:395's `if`) falls through to :404's 1 and
    // prints NOTHING. Probed: `--nowrite -o http://127.0.0.1:1/o.xml` answers `runtime error` /
    // `File write for … refused` / `runtime error` / `xsltApplyStylesheet: forbidden to save to …`,
    // rc 11.
    let forbidding = SecurityPrefs {
        write_network: SecCheck::Forbid,
        ..SecurityPrefs::default()
    };
    assert_eq!(check_write_ctx(&forbidding, "http://h/o.xml", None), 0);
    // A Windows drive letter is scheme `C` — the network arm too (:368-369).
    assert_eq!(check_write_ctx(&forbidding, "C:/x/o.xml", None), 0);
    // The default block: every callback NULL → the check is skipped → 1.
    assert_eq!(
        check_write_ctx(&SecurityPrefs::default(), "http://h/o.xml", None),
        1
    );
    // `--writesubtree` installs WRITE_FILE only, so a network name stays allowed even when the
    // prefix would match it.
    let subtree = SecurityPrefs {
        write_file: SecCheck::Subtree(Some("C:/x".to_string())),
        ..SecurityPrefs::default()
    };
    assert_eq!(check_write_ctx(&subtree, "C:/x/o.xml", None), 1);
}

#[cfg(windows)]
#[test]
fn the_failed_http_mkdir_reports_einval() {
    // The escaped http name decodes to "http://x", so the walk runs `mkdir("http:")`, which FAILS
    // on Windows (':' is invalid in a name — ERROR_INVALID_NAME 123, folded to EINVAL 22). That
    // errno is the stale global errno libxml2's HTTP PUT-at-close line reads: the judge answers
    // `error : Invalid argument` for `-o "%68ttp%3A%2F%2Fx"`.
    let (ret, errno) = check_write_ctx_errno(&SecurityPrefs::default(), "%68ttp%3A%2F%2Fx", None);
    assert_eq!(ret, -1);
    assert_eq!(errno, 22); // EINVAL
    assert_eq!(crate::ioerr::io_error_text(errno), "Invalid argument");
}

#[test]
fn nomkdir_refuses_only_a_missing_directory() {
    // security.c:315-325 — CREATE_DIRECTORY is asked only when the directory
    // does NOT exist (:310-312); an existing one goes through, and so does a
    // plain file name (its "directory" is the cwd, which exists).
    let dir = scratch("m30e5_nomkdir");
    let sec = SecurityPrefs {
        create_dir: SecCheck::Forbid,
        ..SecurityPrefs::default()
    };
    let missing = dir.join("sub").join("o.xml");
    assert_eq!(check_write(&sec, &missing.to_string_lossy()), 0);
    assert!(!dir.join("sub").exists());
    std::fs::create_dir(dir.join("keep")).unwrap();
    let existing = dir.join("keep").join("o.xml");
    assert_eq!(check_write(&sec, &existing.to_string_lossy()), 1);
    assert_eq!(check_write(&sec, "plain.xml"), 1);
}

#[test]
fn writesubtree_matches_a_prefix_only() {
    // xsltproc.c:296-312 — `xmlStrncmp(writesubtree, value, len) == 0`: the value must START with
    // the prefix. Probed p3/p4. The names are NATIVE paths (a Windows backslash path is not a valid
    // URI reference, so it reaches the FILE arm — write_target).
    let dir = scratch("m30e5_subtree");
    let sec = SecurityPrefs {
        write_file: SecCheck::Subtree(Some(dir.join("sub").to_string_lossy().into_owned())),
        ..SecurityPrefs::default()
    };
    // The match still mkdirs the missing directory (CREATE_DIRECTORY is
    // NOT installed by --writesubtree, so the walk runs).
    let inside = dir.join("sub").join("out.xml");
    assert_eq!(check_write(&sec, &inside.to_string_lossy()), 1);
    assert!(dir.join("sub").is_dir());
    // A miss refuses BEFORE any directory work (:296-306).
    let outside = dir.join("other").join("out.xml");
    assert_eq!(check_write(&sec, &outside.to_string_lossy()), 0);
    assert!(!dir.join("other").exists());
    // The compare is a BYTE prefix (xmlStrncmp), not a path-component one:
    // "…\subx" starts with the prefix "…\sub" and is ALLOWED — and its
    // directory (the scratch root) exists, so nothing is created (:310-312).
    let subx = dir.join("subx");
    assert_eq!(check_write(&sec, &subx.to_string_lossy()), 1);
    // A value SHORTER than the prefix never matches (xmlStrncmp stops at
    // the NUL): the directory name alone is refused by the recursion's
    // write_file check — see the quirk test below.
}

#[test]
fn subtree_with_no_value_refuses_everything() {
    // xsltproc.c:302-303 — `writesubtree == NULL` (the flag with NO value,
    // `argv[argc]`) answers 0 for every write.
    let dir = scratch("m30e5_subtree_null");
    let sec = SecurityPrefs {
        write_file: SecCheck::Subtree(None),
        ..SecurityPrefs::default()
    };
    let target = dir.join("o.xml");
    assert_eq!(check_write(&sec, &target.to_string_lossy()), 0);
}

#[test]
fn the_recursive_write_file_check_on_the_directory() {
    // security.c:328 — the recursion re-applies the WRITE_FILE check to the
    // DIRECTORY. The C's quirk (:329-334): a refusal there returns 0, which
    // is NOT < 0, so the outer call still answers 1 — allowed, although
    // nothing was created. It needs a prefix that matches the NAME but NOT
    // its directory: the name minus its LAST byte is LONGER than the
    // directory, so `xmlStrncmp` (which stops at the NUL) refuses it there.
    let dir = scratch("m30e5_quirk");
    let target = dir.join("sub").join("out.xml");
    let target_s = target.to_string_lossy().into_owned();
    let prefix = target_s[..target_s.len() - 1].to_string();
    let sec = SecurityPrefs {
        write_file: SecCheck::Subtree(Some(prefix)),
        ..SecurityPrefs::default()
    };
    // "sub" is missing → the creation branch runs → the recursion on "sub"
    // refuses (write_file) → 0. Then :329 `if (ret == 1)` is FALSE, so the
    // mkdir is SKIPPED, and :333 `ret < 0` is false too — the outer call
    // still answers 1: the open that follows fails on its own.
    assert_eq!(check_write(&sec, &target_s), 1);
    assert!(!dir.join("sub").exists());
}

#[test]
fn check_read_allows_when_no_slot_answers() {
    // The ENGINE block never carries a READ slot (xsltproc.c:629-646), so
    // every shape is allowed — the answer the CLI road gave before the hook.
    let sec = SecurityPrefs::default();
    let ask = SecAsk::Engine(&sec);
    assert_eq!(check_read(&ask, "a.xml", &|_| {}), 1);
    assert_eq!(check_read(&ask, "file:/a/b", &|_| {}), 1);
    assert_eq!(check_read(&ask, "http://h/a", &|_| {}), 1);
    // A NULL-slot HOST hook answers the same: security.c:430's
    // `if (check != NULL)` skips, :436 falls to 1.
    let (hook, _seen) = recording_hook(None);
    let ask = SecAsk::Host(&hook);
    assert_eq!(check_read(&ask, "a.xml", &|_| {}), 1);
}

#[test]
fn check_read_asks_the_right_slot_and_value() {
    // security.c:424-477 — the value each slot receives is the C's:
    // no "://" → READ_FILE on the RAW url (:424-428); "file:" → READ_FILE on
    // the PATH (:448-456); any other scheme → READ_NETWORK on the RAW url
    // (:462-470); a parse failure answers -1 and logs nothing (:440-445).
    let (hook, seen) = recording_hook(Some(1));
    let ask = SecAsk::Host(&hook);
    assert_eq!(check_read(&ask, "a.xml", &|_| {}), 1);
    assert_eq!(check_read(&ask, "file:/a/b", &|_| {}), 1);
    assert_eq!(check_read(&ask, "file://h/a/b", &|_| {}), 1);
    assert_eq!(check_read(&ask, "http://h/a", &|_| {}), 1);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            (SecSlot::ReadFile, "a.xml".to_string()),
            // :424 — "file:/a/b" carries NO "://", so the RAW branch runs:
            // READ_FILE on the whole string (the parse below never sees it).
            (SecSlot::ReadFile, "file:/a/b".to_string()),
            // :448-456 — WITH "://" the parse runs and READ_FILE gets the PATH.
            (SecSlot::ReadFile, "/a/b".to_string()),
            (SecSlot::ReadNet, "http://h/a".to_string()),
        ],
        "the slot AND the value the C would hand the callback"
    );
    // A refusal (:430-435 / :452-457 / :466-471) answers 0.
    let (hook, _seen) = recording_hook(Some(0));
    let ask = SecAsk::Host(&hook);
    assert_eq!(check_read(&ask, "a.xml", &|_| {}), 0);
    // "://x" has no scheme — xmlParseURI fails, the answer is -1 (:440-445).
    let (hook, _seen) = recording_hook(Some(0));
    let ask = SecAsk::Host(&hook);
    assert_eq!(check_read(&ask, "://x", &|_| {}), -1);
}

#[test]
fn check_write_asked_routes_the_hook() {
    // security.c:296-306 — the HOST hook answers the WRITE_FILE check on the
    // name ITSELF: a 0 refuses (nothing is created), a 1 carries on. The
    // network arm (:389-401) asks WRITE_NETWORK with the RAW URL.
    let dir = scratch("m44ib_hooked_write");
    let target = dir.join("sub").join("o.xml");
    let (hook, seen) = recording_hook(Some(0));
    let ask = SecAsk::Host(&hook);
    assert_eq!(
        check_write_ctx_asked(ask, &target.to_string_lossy(), None),
        0
    );
    assert!(!dir.join("sub").exists(), "a refusal creates nothing");
    assert_eq!(
        *seen.lock().unwrap(),
        vec![(SecSlot::WriteFile, target.to_string_lossy().into_owned())],
        "the WRITE_FILE check ran on the name itself"
    );
    // The network arm (:392-401): WRITE_NETWORK with the RAW url.
    let (hook, seen) = recording_hook(Some(0));
    let ask = SecAsk::Host(&hook);
    assert_eq!(check_write_ctx_asked(ask, "http://h/o.xml", None), 0);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![(SecSlot::WriteNet, "http://h/o.xml".to_string())]
    );
    // A 1 answer carries on — the engine's block is NOT consulted on this
    // road (libxslt has ONE block, and the hook replaces it).
    let (hook, _seen) = recording_hook(Some(1));
    let ask = SecAsk::Host(&hook);
    assert_eq!(check_write_ctx_asked(ask, "http://h/o.xml", None), 1);
}

#[test]
fn the_callback_source_answers_the_passed_blocks_slots() {
    // The capi's `xsltCheckRead`/`xsltCheckWrite` exports answer through a
    // closure over the block the HOST passed to the export (security.c:352-478
    // — the `sec` ARGUMENT itself, not a parked run's block). The closure sees
    // the same slot/value pairs the C's callbacks would, and its answer rides
    // back verbatim (security.c:296-306's `if (check != NULL)` shape).
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = std::sync::Arc::clone(&seen);
    let answer = move |slot: SecSlot, value: &str| -> Option<i32> {
        log.lock().unwrap().push((slot, value.to_string()));
        Some(i32::from(value.contains("ok")))
    };
    // check_read (:424-477): no "://" → READ_FILE on the RAW url; a "://" url
    // with the file scheme → READ_FILE on the PATH; any other scheme →
    // READ_NETWORK on the RAW url.
    let ask = SecAsk::Callback(&answer);
    assert_eq!(check_read(&ask, "a.xml", &|_| {}), 0);
    assert_eq!(check_read(&ask, "ok.xml", &|_| {}), 1);
    assert_eq!(check_read(&ask, "file:/ok", &|_| {}), 1);
    assert_eq!(check_read(&ask, "http://h/ok", &|_| {}), 1);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            (SecSlot::ReadFile, "a.xml".to_string()),
            (SecSlot::ReadFile, "ok.xml".to_string()),
            // :424 — "file:/ok" carries NO "://", so the RAW branch runs.
            (SecSlot::ReadFile, "file:/ok".to_string()),
            (SecSlot::ReadNet, "http://h/ok".to_string()),
        ],
        "the slot AND the value the C would hand the callback"
    );
    // check_write_ctx_asked (:296-306 / :389-401): the WRITE_FILE check on the
    // name ITSELF refuses (nothing is created); the network arm asks
    // WRITE_NETWORK with the RAW url.
    seen.lock().unwrap().clear();
    let ask = SecAsk::Callback(&answer);
    assert_eq!(check_write_ctx_asked(ask, "no.xml", None), 0);
    let ask = SecAsk::Callback(&answer);
    assert_eq!(check_write_ctx_asked(ask, "http://h/ok", None), 1);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            (SecSlot::WriteFile, "no.xml".to_string()),
            (SecSlot::WriteNet, "http://h/ok".to_string()),
        ]
    );
}

#[test]
fn external_subset_conditional_sections() {
    let dir = scratch("ext_condsec");
    // The base is a document FILE URI (xmlResolvePath strips the last
    // segment — uri.c:1911-1913), not a bare directory.
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // INCLUDE: content is parsed, declarations apply.
    write_file(&dir, "inc.dtd", "<![INCLUDE[<!ATTLIST a x CDATA \"i\">]]>");
    let (doc, _) = parse_at_ok("<!DOCTYPE a SYSTEM \"inc.dtd\"><a/>", dir_str);
    let a = root_element(&doc);
    assert_eq!(
        doc.get(doc.attribute(a, "x").unwrap()).value.as_deref(),
        Some("i")
    );
    // IGNORE: content is skipped raw — no declarations.
    write_file(&dir, "ign.dtd", "<![IGNORE[<!ATTLIST a x CDATA \"i\">]]>");
    let (doc, _) = parse_at_ok("<!DOCTYPE a SYSTEM \"ign.dtd\"><a/>", dir_str);
    let a = root_element(&doc);
    assert!(doc.attribute(a, "x").is_none());
    // Nested sections track depth.
    write_file(
        &dir,
        "nest.dtd",
        "<![INCLUDE[<!ELEMENT a EMPTY><![IGNORE[<!ELEMENT b EMPTY>]]>]]>",
    );
    parse_at_ok("<!DOCTYPE a SYSTEM \"nest.dtd\"><a/>", dir_str);
    // Bad keyword / missing '[' / EOF inside a section are fatal.
    write_file(&dir, "kw.dtd", "<![FOO[<!ELEMENT a EMPTY>]]>");
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"kw.dtd\"><a/>", dir_str);
    assert!(m.contains("CONDSEC_INVALID_KEYWORD"), "{m}");
    write_file(&dir, "nobs.dtd", "<![INCLUDE <!ELEMENT a EMPTY>]]>");
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"nobs.dtd\"><a/>", dir_str);
    assert!(m.contains("CONDSEC_INVALID"), "{m}");
    write_file(&dir, "eofc.dtd", "<![INCLUDE[<!ELEMENT a EMPTY>");
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"eofc.dtd\"><a/>", dir_str);
    assert!(m.contains("EXT_SUBSET_NOT_FINISHED"), "{m}");
    write_file(&dir, "igneof.dtd", "<![IGNORE[<!ELEMENT a EMPTY>");
    let m = parse_at_err("<!DOCTYPE a SYSTEM \"igneof.dtd\"><a/>", dir_str);
    assert!(m.contains("CONDSEC_NOT_FINISHED"), "{m}");
}

#[test]
fn condsec_allowed_in_external_pe_not_internal() {
    let dir = scratch("ext_pe_cond");
    // The base is a document FILE URI (xmlResolvePath strips the last
    // segment — uri.c:1911-1913), not a bare directory.
    let base = dir.join("doc.xml");
    let dir_str = base.to_str().unwrap();
    // PARSER_EXTERNAL (parser.h:54-57): a conditional section is allowed
    // in an external PE spliced into the internal subset.
    write_file(&dir, "cs.ent", "<![INCLUDE[<!ATTLIST a x CDATA \"c\">]]>");
    let (doc, _) = parse_at_ok(
        "<!DOCTYPE a [<!ENTITY % pe SYSTEM \"cs.ent\">%pe;]><a/>",
        dir_str,
    );
    let a = root_element(&doc);
    assert_eq!(
        doc.get(doc.attribute(a, "x").unwrap()).value.as_deref(),
        Some("c")
    );
    // ... but NOT in internal-PE-spliced text (parser.c:8058).
    let m = parse_at_err(
        "<!DOCTYPE a [<!ENTITY % pe \"<![IGNORE[x]]>\">%pe;]><a/>",
        dir_str,
    );
    assert!(m.contains("INT_SUBSET_NOT_FINISHED"), "{m}");
}

// --- The write refusals ride the handler's sink -----------------------

/// Install a recording sink, run `body`, then clear the sink and hand back
/// what the handler saw. The sink is thread-local (the capi installs it on the
/// run's worker), so the test thread installs and reads it on the same thread.
fn with_sink<T>(body: impl FnOnce() -> T) -> (T, Vec<String>) {
    use crate::runtime::{ErrorSink, LogCall, install_log_sink};
    use std::sync::{Arc, Mutex};
    let calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let rec = Arc::clone(&calls);
    let sink: ErrorSink = Arc::new(move |call: LogCall<'_>| {
        rec.lock().unwrap().push(match call {
            LogCall::Place(place) => format!("{place}\n"),
            LogCall::Text(text) => text.to_string(),
            LogCall::LineEnd => "\n".to_string(),
        });
    });
    install_log_sink(Some(sink));
    let out = body();
    install_log_sink(None);
    (out, calls.lock().unwrap().clone())
}

#[test]
fn the_file_refusal_rides_the_handler_sink() {
    // security.c:302-303 — the refusal rides `xsltTransformError`, so the
    // handler gets the context line FIRST, then the message — TWO calls (the
    // shape xsltutils.c:780-782). A host that replaced the generic handler
    // (PHP does, php_xsl.c:137) turns each into an E_WARNING; a bare stderr
    // write would lose both — the bug54446 road.
    let sec = SecurityPrefs {
        write_file: SecCheck::Forbid,
        ..SecurityPrefs::default()
    };
    let (ret, got) = with_sink(|| {
        check_write_ctx(
            &sec,
            "o.xml",
            Some("runtime error: file style.xsl line 1 element output"),
        )
    });
    assert_eq!(ret, 0);
    assert_eq!(
        got,
        vec![
            "runtime error: file style.xsl line 1 element output\n".to_string(),
            "File write for o.xml refused\n".to_string(),
        ]
    );
}

#[test]
fn the_directory_refusal_rides_the_handler_sink() {
    // security.c:321-323 — the CREATE_DIRECTORY refusal takes the same road,
    // and the message carries the NAME (not the directory), as :321-323 says.
    let dir = scratch("sec_dir_sink");
    let sec = SecurityPrefs {
        create_dir: SecCheck::Forbid,
        ..SecurityPrefs::default()
    };
    let missing = dir.join("sub").join("o.xml");
    let (ret, got) = with_sink(|| {
        check_write_ctx(
            &sec,
            &missing.to_string_lossy(),
            Some("runtime error: file style.xsl line 1 element output"),
        )
    });
    assert_eq!(ret, 0);
    assert!(!dir.join("sub").exists());
    assert_eq!(got.len(), 2);
    assert_eq!(
        got[0],
        "runtime error: file style.xsl line 1 element output\n"
    );
    assert_eq!(
        got[1],
        format!(
            "Directory creation for {} refused\n",
            missing.to_string_lossy()
        )
    );
}

#[test]
fn the_network_refusal_rides_the_handler_sink() {
    // security.c:396-397 — the network arm logs the RAW url through the same
    // xsltTransformError road.
    let sec = SecurityPrefs {
        write_network: SecCheck::Forbid,
        ..SecurityPrefs::default()
    };
    let (ret, got) = with_sink(|| {
        check_write_ctx(
            &sec,
            "http://h/o.xml",
            Some("runtime error: file style.xsl line 1 element output"),
        )
    });
    assert_eq!(ret, 0);
    assert_eq!(
        got,
        vec![
            "runtime error: file style.xsl line 1 element output\n".to_string(),
            "File write for http://h/o.xml refused\n".to_string(),
        ]
    );
}

#[test]
fn a_prefixless_refusal_is_a_single_sink_call() {
    // The library road passes NO prefix (the C's ctxt->inst is NULL after the
    // transform): ONE call carrying just the message — the same bytes the two
    // eprintln!s wrote before the sink existed.
    let sec = SecurityPrefs {
        write_file: SecCheck::Forbid,
        ..SecurityPrefs::default()
    };
    let (ret, got) = with_sink(|| check_write_ctx(&sec, "o.xml", None));
    assert_eq!(ret, 0);
    assert_eq!(got, vec!["File write for o.xml refused\n".to_string()]);
}

#[test]
fn a_refused_file_url_is_checked_by_its_decoded_path() {
    let asked = std::cell::RefCell::new(Vec::new());
    let answer = |slot: SecSlot, value: &str| {
        asked.borrow_mut().push((slot, value.to_string()));
        Some(0)
    };
    let said = std::cell::RefCell::new(Vec::new());
    let report = |text: &str| said.borrow_mut().push(text.to_string());
    let ask = SecAsk::Callback(&answer);
    assert_eq!(check_read(&ask, "file:///a%20b/c.xml#d", &report), 0);
    assert_eq!(check_read(&ask, "file://%zz/x", &report), -1);
    assert_eq!(
        *asked.borrow(),
        [(SecSlot::ReadFile, "/a b/c.xml".to_string())]
    );
    assert_eq!(
        *said.borrow(),
        [
            "Local file read for file:///a%20b/c.xml#d refused",
            "xsltCheckRead: URL parsing failed for file://%zz/x"
        ]
    );
}
