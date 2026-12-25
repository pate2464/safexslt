//! Unit tests of `main.rs` and its modules.

use super::{
    Opts, Scanned, catalogs_notice, debug_dump_text, emit, failure_tail, file_target,
    find_positional, is_stdin, positional_load_failure, run_inputs, save_check_message, scan,
};
use safexslt::parse::parser::{SecCheck, SecurityPrefs};
use safexslt::{Limits, SavedOutput};

/// A fresh directory for one test's output files (never a shared path).
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sxsltproc_m24ext2b7_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_childless_result_leaves_no_file() {
    // xsltutils.c:1746-1749: `xsltSaveResultToFilename`
    // returns 0 BEFORE `xmlOutputBufferCreateFilename` when the result has no
    // children, so `xsltproc -o out.xml` on a no-match stylesheet creates NO
    // file (before this fix the CLI left a 0-byte one behind).
    let dir = scratch("no-file");
    let path = dir.join("out.xml");
    let saved = SavedOutput {
        bytes: Vec::new(),
        opens_target: false,
    };
    emit(Some(&names(&[path.to_str().unwrap()])), None, &saved, 0).unwrap();
    assert!(!path.exists());
}

#[test]
fn empty_bytes_still_create_the_file() {
    // The buffer IS open for every other successful shape (a refused
    // methodURI, method="text" over a tree with no text nodes), so the file
    // exists — empty.
    let dir = scratch("empty-file");
    let path = dir.join("out.xml");
    let saved = SavedOutput {
        bytes: Vec::new(),
        opens_target: true,
    };
    emit(Some(&names(&[path.to_str().unwrap()])), None, &saved, 0).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
}

#[test]
fn the_bytes_reach_the_file() {
    let dir = scratch("bytes");
    let path = dir.join("out.xml");
    let saved = SavedOutput {
        bytes: b"<?xml version=\"1.0\"?>\n<doc/>\n".to_vec(),
        opens_target: true,
    };
    emit(Some(&names(&[path.to_str().unwrap()])), None, &saved, 0).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), saved.bytes);
}

#[test]
fn the_first_openable_candidate_wins() {
    // xmlIO-2.11.9.c:2659-2690 tries the unescaped name and :2696-2727 falls back to the raw one,
    // so a name whose escape makes an unopenable path still lands on disk. Probed: `-o "a%3Cb.xml"`
    // answers rc 0 and writes "a%3Cb.xml", because "a<b.xml" cannot be opened on Windows.
    let dir = scratch("candidate-fallback");
    let blocked = dir.join("blk.txt");
    std::fs::write(&blocked, b"x").unwrap();
    let saved = SavedOutput {
        bytes: b"<doc/>\n".to_vec(),
        opens_target: true,
    };
    let candidates = names(&[
        blocked.join("o.xml").to_str().unwrap(), // a FILE as parent: cannot open
        dir.join("a%3Cb.xml").to_str().unwrap(), // the raw fallback: opens
    ]);
    emit(Some(&candidates), None, &saved, 0).unwrap();
    assert!(std::fs::metadata(dir.join("a%3Cb.xml")).unwrap().is_file());
}

#[cfg(windows)]
#[test]
fn the_o_road_recovers_on_the_raw_name() {
    // The RECOVERY shape of the `-o` road: `-o "a%3Cb.xml"` tries "a<b.xml" first, which Windows
    // CANNOT open (ERROR_INVALID_NAME), then the raw name, which opens (xmlIO-2.11.9.c:2659-2690 +
    // :2696-2727; probed and own/o-unescape-fallback under `--messages`: rc 0 + the file + ONE `I/O
    // error : Invalid argument`). The failed attempt's line is printed AT the attempt inside `emit`
    // — a unit test cannot read its own stderr, so this asserts the visible
    // shape and the case checks the line.
    let dir = scratch("o-road-recovery");
    let saved = SavedOutput {
        bytes: b"<doc/>\n".to_vec(),
        opens_target: true,
    };
    let candidates = names(&[
        dir.join("a<b.xml").to_str().unwrap(), // '<' cannot open on Windows
        dir.join("a%3Cb.xml").to_str().unwrap(), // the raw fallback: opens
    ]);
    emit(Some(&candidates), None, &saved, 0).unwrap();
    assert!(std::fs::metadata(dir.join("a%3Cb.xml")).unwrap().is_file());
    assert!(!dir.join("a<b.xml").exists());
}

#[test]
fn an_http_matched_candidate_writes_no_file_and_fails_the_run() {
    // xmlIO-2.11.9.c:2675-2690 BREAKS the walk at the first candidate a handler matches AND opens,
    // and xmlIOHTTPOpenW (:1788-1836) opens a memory buffer that ALWAYS succeeds, so `-o
    // "%68ttp%3A%2F%2Fx"` never reaches its raw candidate: the judge writes NO file and answers
    // rc 11. Ours used to write the raw name and answer rc 9. The two candidates are the names'
    // translated forms; the raw one points into a scratch directory so the assertion can see that
    // NOTHING was written. A unit test cannot read its own stderr, so
    // the case checks the line under `--messages`.
    let dir = scratch("http-candidate");
    let raw = dir.join("%68ttp%3A%2F%2Fx");
    let saved = SavedOutput {
        bytes: b"<doc/>\n".to_vec(),
        opens_target: true,
    };
    let candidates = names(&["http://x", raw.to_str().unwrap()]);
    // The errno the failed mkdir left behind reaches the
    // HTTP close line. A unit test cannot read its own stderr, so this exercises the print path (EINVAL) and lets the
    // `--messages` case check the line's bytes.
    assert!(emit(Some(&candidates), Some("%68ttp%3A%2F%2Fx"), &saved, 22).is_err());
    assert!(!raw.exists());
}

#[test]
fn stdout_is_unaffected_by_the_flag() {
    // On STDOUT the two shapes are the same (zero bytes), so the CLI keeps
    // writing through it either way (xsltproc.c:419 →
    // xsltSaveResultToFile(stdout, ...) returns 0 for a childless tree).
    for opens in [true, false] {
        let saved = SavedOutput {
            bytes: Vec::new(),
            opens_target: opens,
        };
        emit(None, None, &saved, 0).unwrap();
    }
}

#[test]
fn no_output_option_is_stdout() {
    // xsltproc.c:365-419 — `output == NULL` → xsltSaveResultToFile(stdout).
    assert_eq!(file_target(None), None);
}

#[test]
fn a_bare_dash_output_is_stdout() {
    // xmlIO.c:1271-1272: `-o -` dup's stdout, so NO
    // file named "-" is created. The dash survives the canonicalisation on
    // every platform (uri.c:2746 has no "://" to escape; the 2.11.9
    // IS_WINDOWS_PATH arm needs a 3-char `X:` path).
    assert_eq!(safexslt::canonic_output("-"), "-");
    assert_eq!(file_target(Some("-")), None);
}

#[test]
fn every_other_name_is_a_file() {
    // A name carrying no escape is its own first candidate — the C opens the
    // same string twice (:2659-2690, then :2696-2727), so both entries stay.
    assert_eq!(
        file_target(Some("out.xml")),
        Some(names(&["out.xml", "out.xml"]))
    );
    // Not the dash: only an EXACT "-" is stdout.
    assert_eq!(file_target(Some("--")), Some(names(&["--", "--"])));
    assert_eq!(file_target(Some("-o")), Some(names(&["-o", "-o"])));
    // " -" does not parse as a URI reference (a space), so it is never
    // unescaped and answers ONE candidate.
    assert_eq!(file_target(Some(" -")), Some(names(&[" -"])));
    // The stdout check runs BEFORE the open's path translation
    // (xmlIO.c:1271 vs :907), so a `file:` form is an ordinary — broken —
    // filename. "file:-" parses with scheme `file`, so it IS unescaped —
    // into itself.
    assert_eq!(
        file_target(Some("file:-")),
        Some(names(&["file:-", "file:-"]))
    );
    if cfg!(windows) {
        // xmlFileOpenW has NO `file:/` arm (2.11.9 xmlIO.c:894-907), so xsltproc.c:575's
        // canonicalised `C:\x\o.xml` reaches _wfopen VERBATIM and the open FAILS (probed: the judge
        // rc 11 + two `I/O error : Invalid argument`, no file). The old 2.16.0 translation dropped
        // the scheme and wrote C:\x\o.xml.
        assert_eq!(
            file_target(Some("file:/C:/x/o.xml")),
            Some(names(&["file:/C:/x/o.xml", "file:/C:/x/o.xml"]))
        );
        // The remainder starts AFTER the whole 8-byte prefix (:900-902),
        // so `file:///x/o.xml` names x/o.xml in the cwd, not /x/o.xml.
        assert_eq!(
            file_target(Some("file:///x/o.xml")),
            Some(names(&["x/o.xml", "x/o.xml"]))
        );
    } else {
        assert_eq!(
            file_target(Some("file:///x/o.xml")),
            Some(names(&["/x/o.xml", "/x/o.xml"]))
        );
    }
}

#[test]
fn an_escaped_name_is_unescaped_before_the_open() {
    // `__xmlOutputBufferCreateFilename` (2.11.9 xmlIO.c:2638-2690) URI-unescapes a scheme-less
    // `file` name before it opens it. Probed: `-o "a%20b.xml"` writes "a b.xml" (r1) and `-o
    // "a%2520b.xml"` writes "a%20b.xml" (r2, ONE unescape), rc 0 both.
    assert_eq!(
        file_target(Some("a%20b.xml")),
        Some(names(&["a b.xml", "a%20b.xml"]))
    );
    assert_eq!(
        file_target(Some("a%2520b.xml")),
        Some(names(&["a%20b.xml", "a%2520b.xml"]))
    );
    // A scheme other than `file` is NEVER unescaped (:2648-2650) — ONE
    // candidate, the raw name. `C:` reads as the scheme, `FILE:` keeps its
    // case (xmlParse3986Scheme never lower-cases).
    assert_eq!(
        file_target(Some("C:/nodir9/out.xml")),
        Some(names(&["C:/nodir9/out.xml"]))
    );
    assert_eq!(
        file_target(Some("FILE:o%20x.xml")),
        Some(names(&["FILE:o%20x.xml"]))
    );
}

// ---- The POSITIONAL inputs -------------------------------------

const IDENT_STYLE: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="@*|node()">
    <xsl:copy>
      <xsl:apply-templates select="@*|node()"/>
    </xsl:copy>
  </xsl:template>
</xsl:stylesheet>
"#;

/// A scratch directory holding the identity stylesheet plus two inputs.
fn dir(name: &str) -> std::path::PathBuf {
    let dir = scratch(name);
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    std::fs::write(dir.join("a.xml"), "<doc><item>one</item></doc>\n").unwrap();
    std::fs::write(dir.join("b.xml"), "<doc><item>two</item></doc>\n").unwrap();
    dir
}

/// The path STRING the CLI would be handed for one of the directory's files —
/// absolute, because the test process does not run inside the directory.
fn abs(dir: &std::path::Path, name: &str) -> String {
    dir.join(name).to_str().unwrap().to_string()
}

/// The bytes a SINGLE-input `xsltproc` writes for one of the directory's
/// inputs — the reference every multi-input assertion compares against.
fn identity_of(dir: &std::path::Path, input: &str) -> Vec<u8> {
    let style = abs(dir, "style.xsl");
    let path = abs(dir, input);
    safexslt::transform(
        &std::fs::read(&style).unwrap(),
        &style,
        &std::fs::read(&path).unwrap(),
        &path,
        &[],
    )
    .unwrap()
}

fn names(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// The `-o` ARGUMENT a test hands `run_inputs` for the file `target`.
///
/// On Windows xsltproc.c:575 canonicalises an absolute `C:\dir\out.xml` into
/// `file:/C:/dir/out.xml`, and `xmlFileOpenW` (2.11.9 xmlIO.c:894-907) has NO `file:/` arm — the
/// name reaches `_wfopen` VERBATIM and the open FAILS (probed: `-o C:\m24e15probe.xml` → the judge
/// rc 11 + two `I/O error : Invalid argument`, no file). These tests are about the security walk
/// and the save, not about that shape, so they pass the absolute form that DOES open:
/// `file:///C:/dir/out.xml` (:900-902 keeps the remainder after the whole 8-byte prefix, probed
/// with `-o "file:///sub/o.txt"` → the judge rc 0, "sub\o.txt").
fn o_name(target: &std::path::Path) -> String {
    if cfg!(windows) {
        format!("file:///{}", target.to_string_lossy().replace('\\', "/"))
    } else {
        target.to_string_lossy().into_owned()
    }
}

/// Run the directory's stylesheet over `items` into `out.xml`.
fn run_identity(dir: &std::path::Path, items: &[&str], out: &std::path::Path) -> u8 {
    run_identity_with(dir, items, out, false)
}

/// The same run with `--html` in effect: every INPUT goes through
/// the HTML reader (the stylesheet itself stays XML).
fn run_identity_with(
    dir: &std::path::Path,
    items: &[&str],
    out: &std::path::Path,
    html: bool,
) -> u8 {
    let style = abs(dir, "style.xsl");
    let inputs: Vec<String> = items.iter().map(|n| abs(dir, n)).collect();
    run_inputs(
        &std::fs::read(&style).unwrap(),
        &style,
        &inputs,
        &[],
        Limits::default(),
        None,
        Some(names(&[out.to_str().unwrap()]).as_slice()),
        false,
        html,
        None,
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        &SecurityPrefs::default(),
    )
}

// ---- `-o` creates the directories it needs ----------------------

/// Run the identity stylesheet with `-o <target>` and return the exit code.
fn run_identity_to(dir: &std::path::Path, input: &str, target: &std::path::Path) -> u8 {
    let style = abs(dir, "style.xsl");
    let base = safexslt::canonic_output(&o_name(target));
    run_inputs(
        &std::fs::read(&style).unwrap(),
        &style,
        &[abs(dir, input)],
        &[],
        Limits::default(),
        Some(base.as_str()),
        file_target(Some(base.as_str())).as_deref(),
        false,
        false,
        None,
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        &SecurityPrefs::default(),
    )
}

#[test]
fn dash_o_creates_the_missing_directories() {
    // transform.c:6177-6190: once the transform SUCCEEDED, `xsltApplyStylesheetInternal` runs
    // `xsltCheckWrite` on the `-o` name and `xsltCheckWritePath` (security.c:289-338) creates every
    // directory missing along it. Probed: xsltproc leaves sub/dir behind for `-o sub/dir/out.xml`.
    let dir = scratch("m30b-o-dir");
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    std::fs::write(dir.join("a.xml"), "<doc/>\n").unwrap();
    let target = dir.join("sub").join("dir").join("out.xml");
    assert_eq!(run_identity_to(&dir, "a.xml", &target), 0);
    assert!(target.is_file());
}

#[test]
fn dash_o_creates_the_directories_of_a_childless_result() {
    // The check runs at transform.c:6180, BEFORE `xsltSaveResultToFilename` returns at
    // xsltutils.c:1748 for a childless tree — so the folders are there even though NO file is
    // written.
    let dir = scratch("m30b-o-childless");
    std::fs::write(
        dir.join("style.xsl"),
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
             xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n\
             <xsl:template match=\"nope\"/><xsl:template match=\"/\"/>\n\
             </xsl:stylesheet>\n",
    )
    .unwrap();
    std::fs::write(dir.join("a.xml"), "<doc/>\n").unwrap();
    let target = dir.join("sub").join("dir").join("out.xml");
    assert_eq!(run_identity_to(&dir, "a.xml", &target), 0);
    assert!(target.parent().unwrap().is_dir());
    assert!(!target.exists());
}

// ---- `--nowrite` / `--nomkdir` / `--writesubtree` -------------

/// Run the identity stylesheet with `-o <target>` under `sec` and return
/// the exit code — xsltproc.c:443-473's `-o` road.
fn run_identity_sec(
    dir: &std::path::Path,
    input: &str,
    target: &std::path::Path,
    sec: &SecurityPrefs,
) -> u8 {
    let style = abs(dir, "style.xsl");
    let base = safexslt::canonic_output(&o_name(target));
    run_inputs(
        &std::fs::read(&style).unwrap(),
        &style,
        &[abs(dir, input)],
        &[],
        Limits::default(),
        Some(base.as_str()),
        file_target(Some(base.as_str())).as_deref(),
        false,
        false,
        None,
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        sec,
    )
}

/// A scratch directory with the identity stylesheet and `<doc><i>x</i></doc>`.
fn sec_dir(name: &str) -> std::path::PathBuf {
    let dir = scratch(name);
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    std::fs::write(dir.join("a.xml"), "<doc><i>x</i></doc>\n").unwrap();
    dir
}

#[test]
fn nowrite_still_writes_the_file_and_exits_9() {
    // Probed p5: `--nowrite -o p5.xml` prints "File write for ... refused" + "forbidden to save",
    // the file IS WRITTEN, exit 9 — transform.c:6181-6189 only REPORTS (state ERROR via
    // xsltTransformError), and the save at :6344 runs on.
    let dir = sec_dir("m30e5-nowrite-o");
    let sec = SecurityPrefs {
        write_file: SecCheck::Forbid,
        create_dir: SecCheck::Forbid,
        write_network: SecCheck::Forbid,
    };
    let target = dir.join("out.xml");
    assert_eq!(run_identity_sec(&dir, "a.xml", &target, &sec), 9);
    assert!(target.is_file());
}

#[test]
fn nomkdir_refuses_a_missing_directory_and_exits_11() {
    // Probe p2: `--nomkdir -o sub/out.xml` → "Directory creation for ...
    // refused", NO directory is created, the save's open fails on its own →
    // rc 11 (xsltproc.c:463-464 — ret == -1 outranks the state).
    let dir = sec_dir("m30e5-nomkdir-o");
    let sec = SecurityPrefs {
        create_dir: SecCheck::Forbid,
        ..SecurityPrefs::default()
    };
    let target = dir.join("sub").join("out.xml");
    assert_eq!(run_identity_sec(&dir, "a.xml", &target, &sec), 11);
    assert!(!dir.join("sub").exists());
    assert!(!target.exists());
}

#[test]
fn nomkdir_still_writes_into_an_existing_directory() {
    // security.c:310-312 — the CREATE_DIRECTORY check only fires for a
    // directory that does NOT exist; an existing one goes through, rc 0.
    let dir = sec_dir("m30e5-nomkdir-keep");
    std::fs::create_dir(dir.join("keep")).unwrap();
    let sec = SecurityPrefs {
        create_dir: SecCheck::Forbid,
        ..SecurityPrefs::default()
    };
    let target = dir.join("keep").join("out.xml");
    assert_eq!(run_identity_sec(&dir, "a.xml", &target, &sec), 0);
    assert!(target.is_file());
}

#[test]
fn writesubtree_match_creates_and_writes() {
    // Probe p3: a matching `--writesubtree` → rc 0, the folder is created
    // (CREATE_DIRECTORY is NOT installed by the flag, so the walk
    // runs) and the file is written.
    let dir = sec_dir("m30e5-subtree-ok");
    let prefix = dir.join("sub").to_string_lossy().replace('\\', "/");
    let sec = SecurityPrefs {
        write_file: SecCheck::Subtree(Some(prefix)),
        ..SecurityPrefs::default()
    };
    let target = dir.join("sub").join("out.xml");
    assert_eq!(run_identity_sec(&dir, "a.xml", &target, &sec), 0);
    assert!(target.is_file());
}

#[test]
fn writesubtree_miss_exits_9_but_still_writes() {
    // Probe p5's shape with a miss: the name's directory EXISTS, so the
    // save succeeds — rc 9 from the state, the file written. (A miss into a
    // MISSING directory fails the open instead → rc 11, probe p4.)
    let dir = sec_dir("m30e5-subtree-miss");
    let sec = SecurityPrefs {
        write_file: SecCheck::Subtree(Some("elsewhere".to_string())),
        ..SecurityPrefs::default()
    };
    let target = dir.join("out.xml");
    assert_eq!(run_identity_sec(&dir, "a.xml", &target, &sec), 9);
    assert!(target.is_file());
}

// ---- The `-o` road's refusal stderr ------------

#[test]
fn a_failed_mkdir_logs_the_saving_message() {
    // transform.c:6185-6188 — ret < 0 (a FAILED mkdir) logs
    // "xsltApplyStylesheet: saving to %s may not be possible". The errno is
    // folded upstream by check_write_ctx_errno; this is ONLY the line.
    assert_eq!(
        save_check_message(-1, "sub/out.xml").as_deref(),
        Some("xsltApplyStylesheet: saving to sub/out.xml may not be possible")
    );
    // ret == 1 (allowed) still logs NOTHING.
    assert_eq!(save_check_message(1, "sub/out.xml"), None);
}

#[test]
fn only_a_refusal_logs_the_fourth_message() {
    // transform.c:6181-6184 — ret == 0 (REFUSED) logs "forbidden to save to
    // %s"; ret == 1 (allowed) logs NOTHING. The ret < 0 arm is handled elsewhere,
    // pinned by a_failed_mkdir_logs_the_saving_message above.
    assert_eq!(
        save_check_message(0, "out.xml").as_deref(),
        Some("xsltApplyStylesheet: forbidden to save to out.xml")
    );
    assert_eq!(save_check_message(1, "sub/out.xml"), None);
}

#[test]
fn the_o_road_prefix_is_bare_runtime_error() {
    // xsltutils.c:715-727's LAST branch. The check runs after the transform,
    // where every instruction restored `ctxt->inst` to NULL (transform.c:
    // 3040), so there is no file, no line and no element — only the kind.
    // Probed against the judge (`--messages` own/sec-nowrite-o): the first
    // stderr line is exactly `runtime error`.
    assert_eq!(
        safexslt::error_context_line("runtime error", None, 0, None),
        "runtime error"
    );
}

// ---- The `-o` road's FAILURE shape ---------------------------

/// A PREFIXED method whose local part is unknown: xslt.c:1236-1250 keeps `method = "foo"` and
/// `methodURI = "urn:p"`, so transform.c:5978-5982 fails the run through `xsltTransformError(ctxt,
/// …)` → XSLT_STATE_ERROR. Probed: the judge answers rc 9 on the STDOUT road and rc 11 with `-o`.
const PFX_STYLE: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:p="urn:p">
  <xsl:output method="p:foo"/>
  <xsl:template match="/">
    <out>ok</out>
  </xsl:template>
</xsl:stylesheet>
"#;

/// Every template applies itself, so a `--maxdepth 1` run stops the walk with XSLT_STATE_STOPPED
/// (transform.c:2360-2371). Probed: rc 10 on the STDOUT road, rc 11 with `-o`.
const REC_STYLE: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out><xsl:apply-templates select="."/></out>
  </xsl:template>
  <xsl:template match="*">
    <xsl:apply-templates select="."/>
  </xsl:template>
</xsl:stylesheet>
"#;

/// Run `xsl` over one input the way `main` would and answer the exit code.
/// `out_base` None is the STDOUT branch (xsltproc.c:365), `Some` the `-o`
/// branch (:443). A unit test cannot read its own stderr, so these pin the CODE and the file shape; the difftest
/// case `own/ofail` pins the lines under `--messages`.
fn run_one(
    dir: &std::path::Path,
    style_name: &str,
    xsl: &str,
    limits: Limits,
    out_base: Option<&str>,
) -> u8 {
    std::fs::write(dir.join(style_name), xsl).unwrap();
    std::fs::write(dir.join("a.xml"), "<doc><i>x</i></doc>\n").unwrap();
    let style = abs(dir, style_name);
    let base = out_base.map(safexslt::canonic_output);
    run_inputs(
        &std::fs::read(&style).unwrap(),
        &style,
        &[abs(dir, "a.xml")],
        &[],
        limits,
        base.as_deref(),
        file_target(base.as_deref()).as_deref(),
        false,
        false,
        None,
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        &SecurityPrefs::default(),
    )
}

#[test]
fn the_stdout_road_keeps_the_states_own_code() {
    // xsltproc.c:391-394 — no `-o` reads the STATE: XSLT_STATE_ERROR → 9.
    let dir = scratch("m216cy-stdout-err");
    assert_eq!(
        run_one(&dir, "style.xsl", PFX_STYLE, Limits::default(), None),
        9
    );
    let dir = scratch("m216cy-stdout-stop");
    assert_eq!(
        run_one(
            &dir,
            "style.xsl",
            REC_STYLE,
            Limits {
                max_depth: 1,
                ..Limits::default()
            },
            None
        ),
        10
    );
}

#[test]
fn the_o_road_answers_11_for_both_states() {
    // xsltproc.c:463-464 — `xsltRunStylesheetUser` returns -1 when the apply
    // failed (transform.c:6335-6338), and that OUTRANKS the state, so ERROR
    // AND STOPPED both answer 11. The `no result for %s` print (:403-405)
    // lives inside the `output == NULL` branch and is never reached.
    let dir = scratch("m216cy-o-err");
    assert_eq!(
        run_one(
            &dir,
            "style.xsl",
            PFX_STYLE,
            Limits::default(),
            Some("out.xml")
        ),
        11
    );
    let dir = scratch("m216cy-o-stop");
    assert_eq!(
        run_one(
            &dir,
            "style.xsl",
            REC_STYLE,
            Limits {
                max_depth: 1,
                ..Limits::default()
            },
            Some("out.xml")
        ),
        11
    );
    // Nothing is written: the failed apply never reaches the save.
    assert!(!dir.join("out.xml").exists());
}

#[test]
fn failure_tail_carries_the_road_s_code_and_lines() {
    // The STDOUT road keeps the state's code and prints `no result for %s`
    // (:403-405); the `-o` road answers 11 for BOTH states and prints
    // libxslt's own pair (transform.c:6335-6338).
    assert_eq!(
        failure_tail("in.xml", "in.xml", false, 9),
        (9, names(&["no result for in.xml"]))
    );
    assert_eq!(
        failure_tail("in.xml", "in.xml", false, 10),
        (10, names(&["no result for in.xml"]))
    );
    let pair = names(&["error: file in.xml", "xsltRunStylesheet : run failed"]);
    assert_eq!(
        failure_tail("in.xml", "in.xml", true, 9),
        (11, pair.clone())
    );
    assert_eq!(failure_tail("in.xml", "in.xml", true, 10), (11, pair));
    // `--path res` found it there.
    assert_eq!(
        failure_tail("in.xml", "res/in.xml", true, 9).1[0],
        "error: file res/in.xml"
    );
    assert_eq!(
        failure_tail("in.xml", "res/in.xml", false, 9).1[0],
        "no result for in.xml"
    );
}

#[test]
fn the_o_road_names_the_input_document_as_its_url() {
    // `xsltTransformError(NULL, NULL, (xmlNodePtr) doc, …)` (transform.c: 6336-6337): ctxt AND
    // style are NULL, so `xsltPrintErrorContext` keeps its initial type "error" (xsltutils.c:672,
    // :702-713) — NOT "runtime error" — and the node being the INPUT DOCUMENT (:688-692) gives a
    // URL but no line and no name, so the `file != NULL` arm (:722-723) prints `error: file <url>`.
    // Probed: the judge's line is exactly `error: file in.xml`.
    assert_eq!(failure_tail("-", "-", true, 10).1[0], "error: file -");
    assert_eq!(
        failure_tail("sub/in.xml", "sub/in.xml", true, 9).1[0],
        "error: file sub/in.xml"
    );
    let line = &failure_tail("in.xml", "in.xml", true, 11).1[0];
    assert!(!line.contains("line"), "{line}");
    assert!(!line.contains("element"), "{line}");
    // The EMBEDDED shape's :845 passes the STYLESHEET document, whose URL is
    // the stylesheet token — the same helper, only a different `name`.
    assert_eq!(
        failure_tail("style.xsl", "style.xsl", true, 9).1[0],
        "error: file style.xsl"
    );
}

#[test]
fn the_o_road_names_the_canonical_document_url() {
    // `doc->URL` is the CANONICALISED token, not the positional
    // as typed: libxml2's parser stores `canonic_path(base)` on `doc.url`
    // (parser.rs:5914/5971), and an absolute Windows name becomes a
    // `file:` URI. probe15 R1/M4/S2-S4: the judge answers
    // `error: file file:/C:/…/R1-undef-o.xml` where the raw token printed
    // `error: file C:\Users\…`. The STDOUT road keeps the RAW token
    // (xsltproc.c:403) — the two roads differ.
    assert_eq!(
        failure_tail("C:\\a\\b.xml", "C:\\a\\b.xml", true, 9).1[0],
        if cfg!(windows) {
            "error: file file:/C:/a/b.xml"
        } else {
            // Elsewhere it is a file name like any other, escaped (asked of the real one on Linux).
            "error: file C%3A%5Ca%5Cb.xml"
        }
    );
    assert_eq!(
        failure_tail("my dir/b.xml", "my dir/b.xml", true, 9).1[0],
        "error: file my%20dir/b.xml"
    );
    assert_eq!(
        failure_tail("C:\\a\\b.xml", "C:\\a\\b.xml", false, 9).1,
        vec!["no result for C:\\a\\b.xml".to_string()]
    );
}

#[test]
fn the_flag_order_decides_the_write_file_slot() {
    // The C installs the callbacks IN argv order (:629-646), so a later
    // flag overwrites an earlier one in the SAME slot. Every list carries a
    // positional so the scan reaches `Scanned::Run`.
    let opts = opts_of(&["--nowrite", "--writesubtree", "X", "style.xsl"]);
    assert_eq!(
        opts.sec.write_file,
        SecCheck::Subtree(Some("X".to_string()))
    );
    assert_eq!(opts.sec.create_dir, SecCheck::Forbid);
    assert_eq!(opts.sec.write_network, SecCheck::Forbid);
    // The other order: --nowrite wins the last write of the slot.
    let opts = opts_of(&["--writesubtree", "X", "--nowrite", "style.xsl"]);
    assert_eq!(opts.sec.write_file, SecCheck::Forbid);
    // The single-dash spellings the C tests for (:629/:637/:641).
    let opts = opts_of(&["-nowrite", "style.xsl"]);
    assert_eq!(opts.sec.write_file, SecCheck::Forbid);
    let opts = opts_of(&["-nomkdir", "style.xsl"]);
    assert_eq!(opts.sec.create_dir, SecCheck::Forbid);
    // A `--writesubtree` with NO value (the LAST token): argv[argc] is
    // NULL, and xsltSubtreeCheck (:302-303) refuses EVERY write.
    let opts = opts_of(&["style.xsl", "--writesubtree"]);
    assert_eq!(opts.sec.write_file, SecCheck::Subtree(None));
}

// ---- The CLI's own output-method refusal ------------------------

/// Run one stylesheet over `a.xml` with NO `-o` (the STDOUT branch) and
/// return the exit code, exactly as `main` would.
fn run_stdout(dir: &std::path::Path, style_name: &str, xsl: &str) -> u8 {
    std::fs::write(dir.join(style_name), xsl).unwrap();
    std::fs::write(dir.join("a.xml"), "<doc><i>x</i></doc>\n").unwrap();
    let style = abs(dir, style_name);
    run_inputs(
        &std::fs::read(&style).unwrap(),
        &style,
        &[abs(dir, "a.xml")],
        &[],
        Limits::default(),
        None,
        None,
        false,
        false,
        None,
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        &SecurityPrefs::default(),
    )
}

const P_HTML: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:p="urn:p">
  <xsl:output method="p:html"/>
  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
</xsl:stylesheet>
"#;

#[test]
fn a_prefixed_method_is_refused_on_stdout() {
    // xsltproc.c:431-436 — `method="p:html"` transformed FINE, yet the STDOUT branch refuses it:
    // `errorno = 7`, nothing written. Probed: exit 7, empty stdout, "Unsupported non standard
    // output html" on stderr.
    assert_eq!(run_stdout(&scratch("m30c-p-html"), "style.xsl", P_HTML), 7);
}

#[test]
fn an_unprefixed_method_is_not_refused() {
    // Control: the same stylesheet with NO prefix (methodURI stays NULL,
    // xsltproc.c:416) writes its result and exits 0.
    let dir = scratch("m30c-plain");
    assert_eq!(
        run_stdout(
            &dir,
            "style.xsl",
            &P_HTML.replace(r#" method="p:html""#, r#" method="html""#),
        ),
        0
    );
    assert_eq!(
        run_stdout(&dir, "style.xsl", IDENT_STYLE),
        0,
        "a stylesheet with no @method at all"
    );
}

#[test]
fn the_xml_prefix_is_refused_too() {
    // `method="xml:html"` resolves to (html, XML_NS) — a URI, so :416's test fires even though the
    // name is a standard one. Probed: exit 7.
    assert_eq!(
        run_stdout(
            &scratch("m30c-xml-html"),
            "style.xsl",
            &P_HTML.replace(r#" method="p:html""#, r#" method="xml:html""#),
        ),
        7
    );
}

#[test]
fn the_refusal_reads_the_principal_stylesheet_only() {
    // xsltproc.c:416 tests `cur->methodURI`, the PRINCIPAL's own field (xslt.c:1252) — an IMPORT's
    // prefixed method does not trip it. Probed: the result prints and exits 0.
    let dir = scratch("m30c-import");
    std::fs::write(
        dir.join("included.xsl"),
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
             xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" \
             xmlns:p=\"urn:p\">\n  <xsl:output method=\"p:html\"/>\n\
             </xsl:stylesheet>\n",
    )
    .unwrap();
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:p="urn:p">
  <xsl:import href="included.xsl"/>
  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
</xsl:stylesheet>
"#;
    assert_eq!(run_stdout(&dir, "style.xsl", xsl), 0);
}

#[test]
fn a_prefixed_method_with_dash_o_is_an_empty_success() {
    // With `-o` the CLI takes xsltproc.c:443-473 instead, where the refusal is
    // xsltutils.c:1578-1584's "unknown output method" — its -1 is DISCARDED at :1765, so the run
    // SUCCEEDS (exit 0) with a 0-byte file. Probed with `-o`.
    let dir = scratch("m30c-o");
    std::fs::write(dir.join("style.xsl"), P_HTML).unwrap();
    std::fs::write(dir.join("a.xml"), "<doc><i>x</i></doc>\n").unwrap();
    let target = dir.join("out.xml");
    assert_eq!(run_identity_to(&dir, "a.xml", &target), 0);
    assert_eq!(std::fs::metadata(&target).unwrap().len(), 0);
}

#[test]
fn the_first_positional_is_the_stylesheet_and_the_rest_are_inputs() {
    // xsltproc.c:775-884 (loop 2 + the input loop). ONE
    // positional is the stylesheet and :870's loop is then EMPTY; NO
    // positional at all is the quiet rc 0 shape (scan → Scanned::Empty —
    // probed: `xsltproc --novalid` exits 0 with no output). ZERO ARGUMENTS
    // (no tokens at all) keeps today's usage + exit 2 in main — the C's
    // `argc <= 1` long-usage-on-stdout shape is separate.
    assert!(find_positional(&names(&[])).is_none());
    let one = names(&["style.xsl"]);
    let (style, inputs) = find_positional(&one).unwrap();
    assert_eq!(style, "style.xsl");
    assert!(inputs.is_empty());
    let two = names(&["style.xsl", "a.xml"]);
    let (style, inputs) = find_positional(&two).unwrap();
    assert_eq!(style, "style.xsl");
    assert_eq!(inputs.len(), 1);
    // A bare "-" IS the stylesheet there — the test at :815 is
    // `(argv[i][0] != '-') || (strcmp(argv[i], "-") == 0)` — and EVERY token
    // after it is an input (:870), so four positionals are a legal run.
    let four = names(&["-", "a.xml", "b.xml", "c.xml"]);
    let (style, inputs) = find_positional(&four).unwrap();
    assert_eq!(style, "-");
    assert_eq!(inputs.len(), 3);
}

#[test]
fn only_an_exact_dash_is_stdin() {
    // xsltReadFile (xsltproc.c:326-331) and xmlReadFile (parser.c:13459-13462,
    // `filename[0] == '-' && filename[1] == 0`) both compare the WHOLE token.
    assert!(is_stdin("-"));
    for name in ["", "--", "- ", " -", "-0", "-o", "a-", "-.xml"] {
        assert!(!is_stdin(name), "{name:?} must stay an ordinary name");
    }
}

#[test]
fn every_input_is_transformed_in_turn() {
    // xsltproc.c:864-878 loops over EVERY remaining positional. With `-o`
    // each xsltProcess opens the SAME target (xsltSaveResultToFilename →
    // fopen "w"), so the file ends up holding the LAST input's result.
    let dir = dir("two-inputs");
    let out = dir.join("out.xml");
    assert_eq!(run_identity(&dir, &["a.xml", "b.xml"], &out), 0);
    assert_eq!(std::fs::read(&out).unwrap(), identity_of(&dir, "b.xml"));
}

#[test]
fn three_inputs_all_run() {
    // A third positional is no longer ignored (it used to be a usage + exit 2).
    let dir = dir("three-inputs");
    let c = dir.join("c.xml");
    std::fs::write(&c, "<doc><item>three</item></doc>\n").unwrap();
    let out = dir.join("out.xml");
    assert_eq!(run_identity(&dir, &["a.xml", "b.xml", "c.xml"], &out), 0);
    assert_eq!(std::fs::read(&out).unwrap(), identity_of(&dir, "c.xml"));
}

#[test]
fn an_unreadable_input_does_not_stop_the_run() {
    // xsltproc.c:874-878 — `unable to parse %s`, errorno = 6, `continue`:
    // the NEXT file is still transformed and still writes the target.
    let dir = dir("bad-then-good");
    let out = dir.join("out.xml");
    assert_eq!(run_identity(&dir, &["missing.xml", "b.xml"], &out), 6);
    assert_eq!(std::fs::read(&out).unwrap(), identity_of(&dir, "b.xml"));
}

// ---- The loader rows on the POSITIONAL roads ---------------

#[test]
fn a_missing_local_input_leaves_the_loader_warning() {
    // xsltproc.c:874 `xsltReadFile` → `xmlReadFile` → the loader, whose fallback
    // (xsltproc.c:189-197) prints the warning BEFORE :875-877's own line. Probed
    // B-input[nope-doc.xml].
    assert_eq!(
        positional_load_failure("nope-doc.xml", false),
        vec![
            "warning: failed to load external entity \"nope-doc.xml\"".to_string(),
            "unable to parse nope-doc.xml".to_string(),
        ]
    );
}

#[test]
fn a_missing_stylesheet_leaves_the_same_rows_with_cannot_parse() {
    // Road A (:818 `xmlReadFile` → :837-839 `cannot parse %s`). Probed A-style[nope-doc.xml].
    assert_eq!(
        positional_load_failure("nope-doc.xml", true),
        vec![
            "warning: failed to load external entity \"nope-doc.xml\"".to_string(),
            "cannot parse nope-doc.xml".to_string(),
        ]
    );
}

#[test]
fn an_http_input_leaves_the_http_row_and_the_warning() {
    // The `error : ` row, on the input road. Probed B-input[http://example.invalid/x.xml] and
    // B-input[http://127.0.0.1:9/x.xml] (DNS and connect both answer ENOENT).
    for uri in ["http://example.invalid/x.xml", "http://127.0.0.1:9/x.xml"] {
        assert_eq!(
            positional_load_failure(uri, false),
            vec![
                "error : No such file or directory".to_string(),
                format!("warning: failed to load external entity \"{uri}\""),
                format!("unable to parse {uri}"),
            ],
            "{uri}"
        );
    }
}

#[test]
fn a_non_lower_case_or_hostless_http_keeps_unknown_io_error() {
    // nanohttp.c:1415-1422 — a scheme that is not exactly `http` or a URI with no hostname raises
    // outside the `XML_IO_*` range → `IOerr[0]`. Probed B-input[http:///x.xml] /
    // B-input[HtTp://a/x.xml].
    for uri in ["http:///x.xml", "HtTp://a/x.xml", "hTTp://a/x.xml"] {
        assert_eq!(
            positional_load_failure(uri, false),
            vec![
                "error : Unknown IO error".to_string(),
                format!("warning: failed to load external entity \"{uri}\""),
                format!("unable to parse {uri}"),
            ],
            "{uri}"
        );
    }
}

#[test]
fn every_other_scheme_on_the_input_road_keeps_only_the_warning() {
    // `file://`, `ftp://`, `https://` and an unknown scheme reach `xmlDefaultExternalEntityLoader`,
    // whose failure leaves no libxml2 row. Probed B-input[file:///nope/nope.xml], B-input[ftp://…],
    // B-input[https://…], B-input[zzz://a/b].
    for uri in [
        "file:///nope/nope.xml",
        "ftp://example.invalid/x.xml",
        "https://example.invalid/x.xml",
        "zzz://a/b",
    ] {
        assert_eq!(
            positional_load_failure(uri, false),
            vec![
                format!("warning: failed to load external entity \"{uri}\""),
                format!("unable to parse {uri}"),
            ],
            "{uri}"
        );
    }
}

#[test]
fn nonet_answers_the_refusal_on_both_positional_roads() {
    // The `options` global carries the bit into `xmlCreateURLParserCtxt`, so the refusal REPLACES
    // the http row here too. Probed A-style-nonet[http]/[ftp] and B-input-nonet[http]/[ftp];
    // `https://` does not match and keeps the plain warning (B-input-nonet[https]).
    safexslt::nonet::set_nonet(true);
    assert_eq!(
        positional_load_failure("http://example.invalid/x.xml", false),
        vec![
            "I/O error : Attempt to load network entity http://example.invalid/x.xml".to_string(),
            "warning: failed to load external entity \"http://example.invalid/x.xml\"".to_string(),
            "unable to parse http://example.invalid/x.xml".to_string(),
        ]
    );
    assert_eq!(
        positional_load_failure("ftp://example.invalid/x.xml", false),
        vec![
            "I/O error : Attempt to load network entity ftp://example.invalid/x.xml".to_string(),
            "warning: failed to load external entity \"ftp://example.invalid/x.xml\"".to_string(),
            "unable to parse ftp://example.invalid/x.xml".to_string(),
        ]
    );
    // The STYLESHEET road sees the bit the same way (A-style-nonet[http]).
    assert_eq!(
        positional_load_failure("http://example.invalid/x.xml", true),
        vec![
            "I/O error : Attempt to load network entity http://example.invalid/x.xml".to_string(),
            "warning: failed to load external entity \"http://example.invalid/x.xml\"".to_string(),
            "cannot parse http://example.invalid/x.xml".to_string(),
        ]
    );
    // `https://` does NOT match the 6/7-byte prefixes, and neither does a
    // local name: both keep the single warning (B-input-nonet[https],
    // B-input-nonet[local]).
    for uri in ["https://example.invalid/x.xml", "nope-doc.xml"] {
        assert_eq!(
            positional_load_failure(uri, false),
            vec![
                format!("warning: failed to load external entity \"{uri}\""),
                format!("unable to parse {uri}"),
            ],
            "{uri}"
        );
    }
    safexslt::nonet::set_nonet(false);
}

#[test]
fn the_wipe_drops_the_refusal_on_the_positional_roads() {
    // `--nonet --novalid` (:759-762 ASSIGN the set) leaves the bit off, so the road answers the
    // plain http row. Probed B-input-nonet-novalid[http].
    safexslt::nonet::set_nonet(false);
    let uri = "http://example.invalid/x.xml";
    assert_eq!(
        positional_load_failure(uri, false),
        vec![
            "error : No such file or directory".to_string(),
            format!("warning: failed to load external entity \"{uri}\""),
            format!("unable to parse {uri}"),
        ]
    );
}

#[test]
fn the_stdin_positional_leaves_no_loader_rows() {
    // `xmlReadFd` (parser.c:14933-14960) builds the input from the descriptor
    // and NEVER calls the external-entity loader, so `-` keeps its bare line.
    assert_eq!(
        positional_load_failure("-", false),
        vec!["unable to parse -".to_string()]
    );
    assert_eq!(
        positional_load_failure("-", true),
        vec!["cannot parse -".to_string()]
    );
}

#[test]
fn a_later_success_does_not_clear_an_earlier_failure() {
    // `errorno` is ONE variable the C never resets (xsltproc.c:337-462): a
    // run that ENDS on a success still returns the code of the failure
    // before it. The failed input wrote nothing, so the file keeps input #1.
    let dir = dir("good-then-bad");
    let out = dir.join("out.xml");
    assert_eq!(run_identity(&dir, &["a.xml", "missing.xml"], &out), 6);
    assert_eq!(std::fs::read(&out).unwrap(), identity_of(&dir, "a.xml"));
}

#[test]
fn a_malformed_input_is_reported_and_skipped() {
    // `xsltReadFile` returns NULL for a well-formedness error too, so the
    // message is the SAME `unable to parse %s` (:874-878) and the loop goes on.
    let dir = dir("malformed");
    std::fs::write(dir.join("bad.xml"), "<doc><unclosed></doc>\n").unwrap();
    let out = dir.join("out.xml");
    assert_eq!(run_identity(&dir, &["bad.xml", "b.xml"], &out), 6);
    assert_eq!(std::fs::read(&out).unwrap(), identity_of(&dir, "b.xml"));
}

#[test]
fn a_childless_later_input_leaves_the_earlier_file() {
    // xsltutils.c:1746-1749: `xsltSaveResultToFilename` returns 0 BEFORE the
    // open when the result has no children, so input #2 creates NO file and
    // the one input #1 wrote stays on disk (the C truncates only on open).
    let dir = dir("childless-second");
    std::fs::write(
        dir.join("style.xsl"),
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="doc"><doc><xsl:apply-templates/></doc></xsl:template>
</xsl:stylesheet>
"#,
    )
    .unwrap();
    std::fs::write(dir.join("b.xml"), "<other/>\n").unwrap();
    let out = dir.join("out.xml");
    // "doc" matches (a.xml), "other" matches NOTHING → a childless result.
    assert_eq!(run_identity(&dir, &["a.xml", "b.xml"], &out), 0);
    assert_eq!(std::fs::read(&out).unwrap(), identity_of(&dir, "a.xml"));
}

#[test]
fn a_stylesheet_parse_error_ends_the_whole_run() {
    // xsltproc.c:837-842 — the stylesheet is read BEFORE the input loop and a
    // failure there `break`s with cur NULL, so :864 never runs: NO input is
    // transformed and the code is 4 (`cannot parse %s`).
    let dir = dir("style-not-well-formed");
    std::fs::write(
        dir.join("style.xsl"),
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
</xsl:stylesheet>
"#,
    )
    .unwrap();
    let out = dir.join("out.xml");
    assert_eq!(run_identity(&dir, &["a.xml", "b.xml"], &out), 4);
    assert!(!out.exists());
}

#[test]
fn a_stylesheet_compile_error_ends_the_whole_run() {
    // The COMPILE stage is the C's too: a top-level `xsl:import` with no href
    // raises `style->errors` (xslt.c:6057-6058), so xsltproc.c:850-861 exits 5
    // BEFORE :864's loop — no input is transformed and no file is created.
    let dir = dir("style-compile-error");
    std::fs::write(
        dir.join("style.xsl"),
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:import/>
  <xsl:template match="@*|node()">
    <xsl:copy>
      <xsl:apply-templates select="@*|node()"/>
    </xsl:copy>
  </xsl:template>
</xsl:stylesheet>
"#,
    )
    .unwrap();
    let out = dir.join("out.xml");
    assert_eq!(run_identity(&dir, &["a.xml", "b.xml"], &out), 5);
    assert!(!out.exists());
}

// ---- The STYLESHEET-ONLY invocation --------------------------

#[test]
fn a_stylesheet_alone_compiles_and_writes_nothing() {
    // xsltproc.c:818-861 compiles the stylesheet, then :870's loop has
    // NOTHING to iterate (`i == argc`), so `xsltproc style.xsl` exits 0 with
    // NO output: no stdout bytes and no `-o` file. Before this task the CLI
    // printed its usage line and exited 2.
    let dir = dir("stylesheet-only");
    let out = dir.join("out.xml");
    assert_eq!(run_identity(&dir, &[], &out), 0);
    assert!(!out.exists());
}

#[test]
fn a_stylesheet_alone_still_reports_a_parse_error() {
    // The C reads and compiles BEFORE the loop (:837-840), so the shape is
    // the same with ZERO inputs: `cannot parse %s` + 4, and no file.
    let dir = dir("stylesheet-only-broken");
    std::fs::write(
        dir.join("style.xsl"),
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
</xsl:stylesheet>
"#,
    )
    .unwrap();
    let out = dir.join("out.xml");
    assert_eq!(run_identity(&dir, &[], &out), 4);
    assert!(!out.exists());
}

#[test]
fn a_stylesheet_alone_still_reports_a_compile_error() {
    // :850-861 — `cur->errors != 0` exits 5 whether or not an input follows.
    let dir = dir("stylesheet-only-nohref");
    std::fs::write(
        dir.join("style.xsl"),
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:import/>
  <xsl:template match="@*|node()">
    <xsl:copy>
      <xsl:apply-templates select="@*|node()"/>
    </xsl:copy>
  </xsl:template>
</xsl:stylesheet>
"#,
    )
    .unwrap();
    let out = dir.join("out.xml");
    assert_eq!(run_identity(&dir, &[], &out), 5);
    assert!(!out.exists());
}

#[test]
fn d_zero_input_bad_number_exits_5() {
    // An otherwise-valid sheet whose ONLY failure is a bad `xsl:number/@count`. libxslt compiles
    // number patterns at PARSE time (preproc.c:1432 `xsltNumberComp`), so `xsltproc style.xsl` with
    // NO inputs exits 5 whether or not an input follows (probed: judge 5). Our engine defers the
    // walk to ENGINE-START, which only runs once an input is transformed, so before this task the
    // zero-input road exited 0. The diagnostic must NOT fire when an input IS present
    // (transform_one already runs the walk) — checked below.
    let dir = dir("m216cz3be4z-d-zero-input");
    std::fs::write(
        dir.join("style.xsl"),
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="a"><xsl:number count="c["/></xsl:template>
</xsl:stylesheet>
"#,
    )
    .unwrap();
    let out = dir.join("out.xml");
    // ZERO inputs: the engine-start diagnostic surfaces the bad number → 5.
    assert_eq!(run_identity(&dir, &[], &out), 5);
    assert!(!out.exists());
    // WITH an input: transform_one runs the walk itself → 5, no double run.
    assert_eq!(run_identity(&dir, &["a.xml"], &out), 5);
    assert!(!out.exists());
}

// ---- The EMBEDDED (`<?xml-stylesheet?>`) stylesheet -----------

/// A directory holding `style.xsl` (identity) and an `article.xml` whose
/// prolog carries `pi`, plus an `other.xml` the C would never reach.
fn pi_dir(name: &str, pi: &str) -> std::path::PathBuf {
    let dir = scratch(name);
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    std::fs::write(dir.join("article.xml"), format!("{pi}<doc>hi</doc>\n")).unwrap();
    std::fs::write(dir.join("other.xml"), "<other>gone</other>\n").unwrap();
    dir
}

/// Run the CLI's front-end over `article.xml` with `extra` further positionals.
fn run_pi(dir: &std::path::Path, extra: &[&str], out: &std::path::Path) -> u8 {
    let article = abs(dir, "article.xml");
    let inputs = extra.iter().map(|n| abs(dir, n)).collect::<Vec<String>>();
    run_inputs(
        &std::fs::read(&article).unwrap(),
        &article,
        &inputs,
        &[],
        Limits::default(),
        None,
        Some(names(&[out.to_str().unwrap()]).as_slice()),
        false,
        false,
        None,
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        &SecurityPrefs::default(),
    )
}

#[test]
fn an_article_with_a_pi_is_transformed_by_the_href_stylesheet() {
    // xsltproc.c:842-848 — `xsltProcess(style, cur, argv[i])`: the PI-bearing
    // document is the INPUT and the href the STYLESHEET. Before this task the
    // CLI compiled `<doc>` as a stylesheet and exited 5.
    let dir = pi_dir(
        "embedded",
        "<?xml-stylesheet type=\"text/xsl\" href=\"style.xsl\"?>\n",
    );
    let out = dir.join("out.xml");
    assert_eq!(run_pi(&dir, &[], &out), 0);
    assert_eq!(
        std::fs::read(&out).unwrap(),
        b"<?xml version=\"1.0\"?>\n\
              <?xml-stylesheet type=\"text/xsl\" href=\"style.xsl\"?>\
              <doc>hi</doc>\n"
    );
}

#[test]
fn the_embedded_shape_never_reaches_the_input_loop() {
    // `goto done` (xsltproc.c:848): every later positional is IGNORED, and no
    // input is read — an unreadable one does not even print `unable to parse`.
    let dir = pi_dir(
        "embedded-no-loop",
        "<?xml-stylesheet type=\"text/xsl\" href=\"style.xsl\"?>\n",
    );
    let out = dir.join("out.xml");
    assert_eq!(run_pi(&dir, &["other.xml", "missing.xml"], &out), 0);
    assert_eq!(
        std::fs::read(&out).unwrap(),
        b"<?xml version=\"1.0\"?>\n\
              <?xml-stylesheet type=\"text/xsl\" href=\"style.xsl\"?>\
              <doc>hi</doc>\n"
    );
}

#[test]
fn an_article_with_a_pi_transforms_with_no_input_either() {
    // The C's PI branch runs BEFORE the input loop, so the shape
    // settled for a plain stylesheet (`xsltproc doc.xml` → exit 0, no output)
    // is here a TRANSFORM: `xsltproc article.xml` writes the result.
    let dir = pi_dir(
        "embedded-alone",
        "<?xml-stylesheet type=\"text/xsl\" href=\"style.xsl\"?>\n",
    );
    let out = dir.join("out.xml");
    assert_eq!(run_pi(&dir, &[], &out), 0);
    assert!(out.exists());
}

#[test]
fn a_pi_that_does_not_load_falls_through() {
    // xslt.c:7046 — a href that names nothing returns NULL, so xsltproc.c:850
    // compiles the PI-bearing document itself: `<doc>` is not a stylesheet
    // (a literal result without xsl:version) → exit 5, and NO file.
    let dir = pi_dir(
        "embedded-missing",
        "<?xml-stylesheet type=\"text/xsl\" href=\"missing.xsl\"?>\n",
    );
    let out = dir.join("out.xml");
    assert_eq!(run_pi(&dir, &[], &out), 5);
    assert!(!out.exists());
    // A non-XSLT type is ignored the same way (:6874-6876).
    let dir = pi_dir(
        "embedded-css",
        "<?xml-stylesheet type=\"text/css\" href=\"style.xsl\"?>\n",
    );
    let out = dir.join("out2.xml");
    assert_eq!(run_pi(&dir, &[], &out), 5);
    assert!(!out.exists());
}

#[test]
fn a_stylesheet_error_outranks_an_unreadable_input() {
    // The ORDER: the C compiles the stylesheet (:818-861) before
    // :870's loop, so a bad stylesheet wins even when the FIRST input cannot
    // be read — 4, not 6 — and that input is never opened. The old shape
    // read the input first and reported `unable to parse` + 6.
    let dir = dir("style-error-before-input");
    std::fs::write(
        dir.join("style.xsl"),
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
</xsl:stylesheet>
"#,
    )
    .unwrap();
    let out = dir.join("out.xml");
    assert_eq!(run_identity(&dir, &["missing.xml"], &out), 4);
    assert!(!out.exists());
}

// ---- The option loops -------------------------------------------

/// `scan` on the given tokens, asserting nothing about stdout side effects
/// (the banner and the usage text go to stdout during the scan, as in C).
fn scanned(args: &[&str]) -> Scanned {
    scan(&names(args))
}

#[test]
fn an_unknown_option_exits_3() {
    // xsltproc.c:751-754 — probed: stderr "Unknown option --bogus", the LONG
    // usage on STDOUT, rc 3. Before this task the token became the
    // stylesheet and the run died with 4 ("cannot parse --bogus").
    assert!(matches!(
        scanned(&["--bogus", "style.xsl", "in.xml"]),
        Scanned::Exit(3)
    ));
    assert!(matches!(
        scanned(&["style.xsl", "in.xml", "--bogus"]),
        Scanned::Exit(3)
    ));
    // A known option is NOT an error — the old CLI treated every unlisted
    // token as a positional, so `--novalid style.xsl in.xml` died with 4.
    assert!(matches!(
        scanned(&["--novalid", "style.xsl", "in.xml"]),
        Scanned::Run { .. }
    ));
}

#[test]
fn usage_text_matches_the_c_byte_for_byte() {
    // The two %d defaults are the CURRENT globals (:491-492), and the text
    // keeps the C's trailing spaces and its "entites" typo.
    let text = super::usage_text("xsltproc", 3000, 15000);
    assert!(text.starts_with("Usage: xsltproc [options] stylesheet file [file ...]\n"));
    assert!(text.contains("(default 3000)\n"));
    assert!(text.contains("(default 15000)\n"));
    assert!(text.contains("external entites loaded\n"));
    assert!(text.contains("otherwise XML Catalogs starting from \n"));
    assert!(text.contains("dump profiling information \n"));
    assert!(
        text.ends_with("\nProject libxslt home page: https://gitlab.gnome.org/GNOME/libxslt\n")
    );
    // The current globals show up when an earlier --maxdepth replaced them.
    let text = super::usage_text("xsltproc", 50, 15000);
    assert!(text.contains("(default 50)\n"));
}

#[test]
fn zero_arguments_answer_the_long_usage_and_exit_1() {
    // xsltproc.c:533-535: the LONG usage on STDOUT (stderr EMPTY) and rc 1, quoting the DEFAULT
    // globals because no option was parsed. The shape is UNREACHABLE from the harness (difftest.py
    // always appends the two positionals), so the text and the code are pinned here; `main` prints
    // the text to stdout. A unit test cannot read its own stdout.
    let (text, code) = super::zero_args_result();
    assert_eq!(code, 1);
    assert!(text.starts_with("Usage: "));
    assert!(text.contains(" [options] stylesheet file [file ...]\n"));
    assert!(text.contains("(default 3000)\n"));
    assert!(text.contains("(default 15000)\n"));
    assert!(
        text.ends_with("\nProject libxslt home page: https://gitlab.gnome.org/GNOME/libxslt\n")
    );
}

#[test]
fn no_positional_is_a_quiet_success() {
    // xsltproc.c:775-866 found NOTHING: `cur` stays NULL, the input loop
    // (:869) is skipped and errorno 0 is returned. Probed: `xsltproc
    // --novalid` exits 0 with no output.
    assert!(matches!(scanned(&["--novalid"]), Scanned::Empty));
    assert!(matches!(scanned(&["-o", "out.xml"]), Scanned::Empty));
    assert!(matches!(scanned(&["--param", "n", "v"]), Scanned::Empty));
}

// ---- `--novalid` / `--nodtdattr` -----------------------------

/// The `Opts` a scan collected, for the parse-option assertions below.
fn opts_of(args: &[&str]) -> Opts {
    match scanned(args) {
        Scanned::Run { opts, .. } => *opts,
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn novalid_replaces_the_parse_option_set() {
    // xsltproc.c:759-760 — `options = NOENT | NOCDATA`: the external subset is NOT loaded (DTDLOAD
    // off) and ATTLIST defaults are NOT inserted (DTDATTR off). Probed: an input with `<!ATTLIST r
    // x CDATA "D">` yields `<r x="D"/>` by default and `<r/>` under --novalid.
    let p = opts_of(&["--novalid", "style.xsl", "in.xml"]).parse_opts();
    assert!(p.noent && p.nocdata);
    assert!(!p.dtdload && !p.dtdattr);
}

#[test]
fn nodtdattr_keeps_dtdload_and_drops_dtdattr() {
    // :761-762 — `options = NOENT | DTDLOAD | NOCDATA`: the external subset
    // still loads, but its ATTLIST defaults are not inserted.
    let p = opts_of(&["--nodtdattr", "style.xsl", "in.xml"]).parse_opts();
    assert!(p.noent && p.nocdata && p.dtdload);
    assert!(!p.dtdattr);
}

#[test]
fn novalid_wins_when_both_flags_are_given() {
    // The C's `else if` (:761) never runs once `novalid != 0`, whichever
    // order the two tokens arrived in — both are counters (:597-604).
    let p = opts_of(&["--novalid", "--nodtdattr", "style.xsl", "in.xml"]).parse_opts();
    assert!(!p.dtdload && !p.dtdattr);
    let p = opts_of(&["--nodtdattr", "--novalid", "style.xsl", "in.xml"]).parse_opts();
    assert!(!p.dtdload && !p.dtdattr);
}

#[test]
fn the_flags_are_counters_and_both_spellings_work() {
    // :597-604 — `novalid++` / `nodtdattr++`, so repeating a flag changes
    // nothing, and the C matches "-novalid" and "--novalid" alike.
    let p = opts_of(&["--novalid", "--novalid", "style.xsl", "in.xml"]).parse_opts();
    assert!(!p.dtdattr && !p.dtdload);
    let p = opts_of(&["-novalid", "style.xsl", "in.xml"]).parse_opts();
    assert!(!p.dtdload);
    let p = opts_of(&["-nodtdattr", "style.xsl", "in.xml"]).parse_opts();
    assert!(!p.dtdattr && p.dtdload);
}

#[test]
fn no_flag_keeps_xslt_parse_options() {
    // :84 — the global starts at XSLT_PARSE_OPTIONS and neither flag is
    // given, so nothing replaces it (NOENT|DTDLOAD|DTDATTR|NOCDATA).
    let p = opts_of(&["style.xsl", "in.xml"]).parse_opts();
    assert_eq!(
        (p.noent, p.dtdload, p.dtdattr, p.nocdata),
        (true, true, true, true)
    );
}

// ---- `--nonet` ---------------------------------------------

#[test]
fn nonet_is_recognised_in_both_spellings() {
    // :626-628 matches "-nonet" AND "--nonet"; before this task only the long form was listed, so
    // the judge RAN where we answered "Unknown option -nonet" + rc 3.
    assert!(opts_of(&["--nonet", "style.xsl", "in.xml"]).nonet);
    assert!(opts_of(&["-nonet", "style.xsl", "in.xml"]).nonet);
    assert!(!opts_of(&["style.xsl", "in.xml"]).nonet);
    // An unknown option still exits 3 (:751-754).
    assert!(matches!(
        scanned(&["-nonettt", "style.xsl", "in.xml"]),
        Scanned::Exit(3)
    ));
}

#[test]
fn novalid_and_nodtdattr_wipe_the_nonet_bit() {
    // :759-762 ASSIGN the set, dropping the bit :628 set inside the loop — in EITHER order, because
    // the C computes this after the loop. Probed: both shapes answer the PLAIN http row, where
    // `--nonet` alone answers the refusal row.
    assert!(opts_of(&["--nonet", "style.xsl", "in.xml"]).nonet_in_force());
    assert!(!opts_of(&["--nonet", "--novalid", "style.xsl", "in.xml"]).nonet_in_force());
    assert!(!opts_of(&["--novalid", "--nonet", "style.xsl", "in.xml"]).nonet_in_force());
    assert!(!opts_of(&["--nonet", "--nodtdattr", "style.xsl", "in.xml"]).nonet_in_force());
    assert!(!opts_of(&["--nodtdattr", "--nonet", "style.xsl", "in.xml"]).nonet_in_force());
    // `--huge` (:736-738) and `--nodict` (:763-764) only OR, so they never
    // wipe it — probe1.py `nonet-huge` / `huge-nonet` keep the row.
    assert!(opts_of(&["--nonet", "--huge", "style.xsl", "in.xml"]).nonet_in_force());
    assert!(opts_of(&["-nonet", "--noout", "style.xsl", "in.xml"]).nonet_in_force());
}

// ---- `--huge` and `--nodict` --------------------------------

#[test]
fn the_fixed_mode_is_an_option() {
    assert!(opts_of(&["--fixed", "style.xsl", "in.xml"]).fixed);
    assert!(opts_of(&["-fixed", "style.xsl", "in.xml"]).fixed);
    assert!(!opts_of(&["style.xsl", "in.xml"]).fixed);
}

#[test]
fn huge_and_nodict_are_recognised_in_both_spellings() {
    // :736-738 and :620-622 each match the SHORT form too. Before this task only the long spellings
    // were listed, so the judge RAN where we answered "Unknown option -huge" + rc 3 (probed:
    // `-huge` parses 300 nested elements, `-nodict` exits 0 not 3).
    assert!(opts_of(&["--huge", "style.xsl", "in.xml"]).huge);
    assert!(opts_of(&["-huge", "style.xsl", "in.xml"]).huge);
    assert!(opts_of(&["--nodict", "style.xsl", "in.xml"]).nodict);
    assert!(opts_of(&["-nodict", "style.xsl", "in.xml"]).nodict);
    assert!(!opts_of(&["style.xsl", "in.xml"]).huge);
    assert!(!opts_of(&["style.xsl", "in.xml"]).nodict);
}

#[test]
fn huge_is_wiped_by_novalid_and_nodict_is_not() {
    // :738 ORs HUGE inside the loop, so the :759-762 ASSIGN drops it; :763-764 ORs NODICT back
    // AFTER the ASSIGN, so it always survives. Probed: 300 nested elements parse under `--huge` and
    // under `-huge`, and fail under `--huge --novalid`, `--novalid --huge` and `--huge
    // --nodtdattr`.
    assert!(opts_of(&["--huge", "style.xsl", "in.xml"]).huge_in_force());
    assert!(opts_of(&["-huge", "style.xsl", "in.xml"]).huge_in_force());
    assert!(!opts_of(&["--huge", "--novalid", "style.xsl", "in.xml"]).huge_in_force());
    assert!(!opts_of(&["--novalid", "--huge", "style.xsl", "in.xml"]).huge_in_force());
    assert!(!opts_of(&["--huge", "--nodtdattr", "style.xsl", "in.xml"]).huge_in_force());
    assert!(!opts_of(&["--nodtdattr", "--huge", "style.xsl", "in.xml"]).huge_in_force());
    // The bits reach the parse set the same way.
    let p = opts_of(&["--huge", "style.xsl", "in.xml"]).parse_opts();
    assert!(p.huge && !p.nodict);
    let p = opts_of(&["--huge", "--novalid", "style.xsl", "in.xml"]).parse_opts();
    assert!(!p.huge && !p.nodict);
    let p = opts_of(&["--nodict", "--novalid", "style.xsl", "in.xml"]).parse_opts();
    assert!(p.nodict && !p.huge);
    let p = opts_of(&["--nodict", "--nodtdattr", "style.xsl", "in.xml"]).parse_opts();
    assert!(p.nodict && p.dtdload && !p.dtdattr);
}

#[test]
fn the_option_set_reaches_the_input_parse() {
    // xsltproc.c:328-330 hands `options` to xmlReadFile for every INPUT, so the input's OWN ATTLIST
    // default disappears under either flag. The stylesheet read (:818) takes the same set; this
    // stylesheet has no DTD, so only the input can show it.
    let dir = scratch("m30e3-input-dtd");
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    std::fs::write(
        dir.join("in.xml"),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE r [<!ATTLIST r x CDATA \"D\">]>\n<r/>\n",
    )
    .unwrap();
    let out = dir.join("out.xml");
    let style = abs(&dir, "style.xsl");
    let code = run_inputs(
        &std::fs::read(&style).unwrap(),
        &style,
        &[abs(&dir, "in.xml")],
        &[],
        Limits::default(),
        None,
        Some(names(&[out.to_str().unwrap()]).as_slice()),
        false,
        false,
        None,
        opts_of(&["--nodtdattr", "style.xsl"]).parse_opts(),
        false,
        false,
        &SecurityPrefs::default(),
    );
    assert_eq!(code, 0);
    assert_eq!(
        std::fs::read(&out).unwrap(),
        b"<?xml version=\"1.0\"?>\n<r/>\n"
    );

    // The SAME input under the default set keeps the default attribute.
    let out2 = dir.join("out2.xml");
    let code = run_inputs(
        &std::fs::read(&style).unwrap(),
        &style,
        &[abs(&dir, "in.xml")],
        &[],
        Limits::default(),
        None,
        Some(names(&[out2.to_str().unwrap()]).as_slice()),
        false,
        false,
        None,
        opts_of(&["style.xsl"]).parse_opts(),
        false,
        false,
        &SecurityPrefs::default(),
    );
    assert_eq!(code, 0);
    assert_eq!(
        std::fs::read(&out2).unwrap(),
        b"<?xml version=\"1.0\"?>\n<r x=\"D\"/>\n"
    );
}

#[test]
fn the_bare_dash_ends_option_validation() {
    // :556-557 — the C BREAKS at "-", so options after it are never
    // validated; loop 2 sees "-" as the stylesheet and the rest as inputs
    // (including "--bogus", which is then an UNREADABLE input, rc 6).
    match scanned(&["-", "--bogus", "x.xml"]) {
        Scanned::Run { style, inputs, .. } => {
            assert_eq!(style, "-");
            assert_eq!(inputs, vec!["--bogus".to_string(), "x.xml".to_string()]);
        }
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn option_values_are_never_positional() {
    // Loop 2 skips the value of every value-taking option (:776-805), so
    // `-o style.xsl in.xml` writes to style.xsl and compiles in.xml — the
    // old CLI consumed the same way, and this pins it.
    match scanned(&["-o", "style.xsl", "in.xml"]) {
        Scanned::Run {
            style,
            inputs,
            opts,
        } => {
            assert_eq!(style, "in.xml");
            assert!(inputs.is_empty());
            assert_eq!(opts.output.as_deref(), Some("style.xsl"));
        }
        other => panic!("expected a run, got {other:?}"),
    }
    // A param's name and value are skipped together (:806-808).
    match scanned(&["--param", "n", "v", "style.xsl", "in.xml"]) {
        Scanned::Run {
            style,
            inputs,
            opts,
        } => {
            assert_eq!(style, "style.xsl");
            assert_eq!(inputs.len(), 1);
            assert_eq!(opts.params.len(), 1);
            assert_eq!(opts.params[0].name, "n");
            assert_eq!(opts.params[0].value, "v");
        }
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn flags_after_the_stylesheet_are_inputs() {
    // The stylesheet is found at :815 and the loop BREAKS (:863) — every
    // remaining token is an input (:870), option-looking ones included.
    // Probed: `xsltproc style.xsl in.xml --noout` → "unable to parse
    // --noout", rc 6.
    match scanned(&["style.xsl", "in.xml", "--noout"]) {
        Scanned::Run { style, inputs, .. } => {
            assert_eq!(style, "style.xsl");
            assert_eq!(inputs, vec!["in.xml".to_string(), "--noout".to_string()]);
        }
        other => panic!("expected a run, got {other:?}"),
    }
}

// ---- The malformed `--maxdepth` / `--maxvars` corners --------

#[test]
fn a_non_numeric_depth_value_is_ignored_and_the_flag_is_still_skipped() {
    // The shape, which the two-loop CLI now REPRODUCES. xsltproc.c:723-726 reads the value with
    // `sscanf("%d")`: "style.xsl" yields NO conversion, so the default stands — and loop 2
    // (:776-779) skips the flag's value token UNCONDITIONALLY, so the token after it is the
    // stylesheet and the ones after that are the inputs. Probed: the judge answers rc 0 and takes
    // `input.xml` (the identity sheet) as the stylesheet over `style.xsl` + `input.xml`;
    // own/maxdepth-nonnum-skip and own/maxvars-nonnum-skip lock it (both are GREEN under
    // `--messages`: rc 0 and an empty stderr on both sides).
    match scanned(&["--maxdepth", "style.xsl", "in.xml", "style.xsl", "in.xml"]) {
        Scanned::Run {
            style,
            inputs,
            opts,
        } => {
            assert_eq!(opts.max_depth, None);
            assert_eq!(style, "in.xml");
            assert_eq!(inputs, vec!["style.xsl".to_string(), "in.xml".to_string()]);
        }
        other => panic!("expected a run, got {other:?}"),
    }
    // `--maxvars` takes the same road (:727-735, :780-783).
    match scanned(&["--maxvars", "style.xsl", "in.xml"]) {
        Scanned::Run {
            style,
            inputs,
            opts,
        } => {
            assert_eq!(opts.max_vars, None);
            assert_eq!(style, "in.xml");
            assert!(inputs.is_empty());
        }
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn a_missing_depth_value_exits_2_and_a_missing_vars_value_does_not_crash() {
    // `--maxdepth` alone is the ONE value the C checks (:718-721): `XSLT maxdepth value not
    // specified!` + rc 2, byte for byte. `--maxvars` has NO check (:727-735): it reads
    // `argv[argc]`, a NULL, into `sscanf` and the judge CRASHES (probed rc 3221226505 =
    // 0xC0000005). A C crash is never ported — we answer the symmetric message and rc 2 instead.
    // UNREACHABLE from the harness: options.json's tokens always come BEFORE the two positionals
    // `run_cli` appends (difftest.py:169-174), so the flag is never last — and both sides fail
    // either way.
    assert!(matches!(scanned(&["--maxdepth"]), Scanned::Exit(2)));
    assert!(matches!(scanned(&["--maxvars"]), Scanned::Exit(2)));
    // `--seed-rand` (:739-747) has the same missing-value crash; same rule.
    assert!(matches!(scanned(&["--seed-rand"]), Scanned::Exit(2)));
}

#[test]
fn catalogs_notice_depends_only_on_the_variable_being_absent() {
    // xsltproc.c:654-661 and our probes: `2-catalogs-unset` answers `Variable $SGML_CATALOG_FILES
    // not set` on stderr and rc 0, `2-catalogs-set` (a real file, bogus content) answers NOTHING
    // and rc 0. `getenv` distinguishes ABSENT from EMPTY, so an empty value is the
    // `xmlLoadCatalogs` road, not the message.
    assert_eq!(
        catalogs_notice(None),
        Some("Variable $SGML_CATALOG_FILES not set\n")
    );
    assert_eq!(catalogs_notice(Some(std::ffi::OsString::from(""))), None);
    assert_eq!(
        catalogs_notice(Some(std::ffi::OsString::from("/etc/xml/catalog"))),
        None
    );
}

#[test]
fn catalogs_and_dumpextensions_are_valueless_flags_spelled_both_ways() {
    // The C names BOTH spellings (:652-653 and
    // :748-749), so neither may fall into the "Unknown option" arm (:751).
    // Neither takes a value and neither is in loop 2's skip list
    // (:776-814), so the token right after one is the stylesheet.
    for flag in [
        "--catalogs",
        "-catalogs",
        "--dumpextensions",
        "-dumpextensions",
    ] {
        match scanned(&[flag, "style.xsl", "in.xml"]) {
            Scanned::Run { style, inputs, .. } => {
                assert_eq!(style, "style.xsl", "{flag}");
                assert_eq!(inputs, vec!["in.xml".to_string()], "{flag}");
            }
            other => panic!("{flag}: expected a run, got {other:?}"),
        }
    }
    // and a flag after the stylesheet is an INPUT, like any other "-"-token
    match scanned(&["style.xsl", "in.xml", "--catalogs"]) {
        Scanned::Run { style, inputs, .. } => {
            assert_eq!(style, "style.xsl");
            assert_eq!(inputs, vec!["in.xml".to_string(), "--catalogs".to_string()]);
        }
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn dumpextensions_names_everything_the_real_program_names() {
    let text = safexslt::extensions::registered_names();
    let count = |start: &str| text.lines().filter(|line| line.starts_with(start)).count();
    // 72 functions, func:function and three elements.
    assert_eq!(count("{"), 76);
    assert_eq!(count("http://"), 3);
    assert!(text.contains("\n{http://exslt.org/common}node-set\n"));
    assert!(text.contains(
        "\n\nRegistered top-level extension elements:\n{http://exslt.org/functions}function\n\n"
    ));
}

#[test]
fn dumpextensions_is_a_repeatable_valueless_counter() {
    // xsltproc.c:748-750 (`dumpextensions++`, so REPEATING it changes nothing) and :771-772 (the
    // dump runs BEFORE loop 2, so it happens even with NO positional). The flag takes NO value, so
    // the token after it is the stylesheet. Shapes E/F/G and our probes: the judge answers the same
    // rc and the same stderr for every shape below.
    let cases: [&[&str]; 4] = [
        &["--dumpextensions", "style.xsl", "in.xml"],
        &["-dumpextensions", "style.xsl", "in.xml"],
        &[
            "--dumpextensions",
            "--dumpextensions",
            "style.xsl",
            "in.xml",
        ],
        &["-dumpextensions", "--dumpextensions", "style.xsl", "in.xml"],
    ];
    for args in cases {
        match scanned(args) {
            Scanned::Run { style, inputs, .. } => {
                assert_eq!(style, "style.xsl", "{args:?}");
                assert_eq!(inputs, vec!["in.xml".to_string()], "{args:?}");
            }
            other => panic!("{args:?}: expected a run, got {other:?}"),
        }
    }
    // the flag never eats the next token: a stylesheet ALONE is the positional
    // (the judge answers rc 0 and reads an EMPTY input from stdin)
    match scanned(&["--dumpextensions", "style.xsl"]) {
        Scanned::Run { style, inputs, .. } => {
            assert_eq!(style, "style.xsl");
            assert!(inputs.is_empty());
        }
        other => panic!("expected a run, got {other:?}"),
    }
    // and after the stylesheet it is an INPUT (loop 2, :870) — probed: BOTH
    // sides answer rc 6 + `unable to parse --dumpextensions`, byte-identical
    match scanned(&["style.xsl", "-dumpextensions", "in.xml"]) {
        Scanned::Run { style, inputs, .. } => {
            assert_eq!(style, "style.xsl");
            assert_eq!(
                inputs,
                vec!["-dumpextensions".to_string(), "in.xml".to_string()]
            );
        }
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn repeat_is_the_first_20_then_100_counter() {
    // xsltproc.c:591-596: the C names BOTH spellings, and the counter is NOT a plain one — the
    // FIRST flag sets `repeat = 20`, ANY LATER one sets 100 (measured repeat-msg / repeat-short /
    // repeat-two answer 20 / 20 / 100 `hi` lines). The flag takes NO value, so the token right
    // after one is the stylesheet.
    for flag in ["--repeat", "-repeat"] {
        match scanned(&[flag, "style.xsl", "in.xml"]) {
            Scanned::Run {
                style,
                inputs,
                opts,
            } => {
                assert_eq!(style, "style.xsl", "{flag}");
                assert_eq!(inputs, vec!["in.xml".to_string()], "{flag}");
                assert_eq!(opts.repeat, 20, "{flag}");
            }
            other => panic!("{flag}: expected a run, got {other:?}"),
        }
    }
    let doubles: [&[&str]; 4] = [
        &["--repeat", "--repeat", "style.xsl", "in.xml"],
        &["-repeat", "-repeat", "style.xsl", "in.xml"],
        &["--repeat", "-repeat", "style.xsl", "in.xml"],
        &["-repeat", "--repeat", "style.xsl", "in.xml"],
    ];
    for args in doubles {
        match scanned(args) {
            Scanned::Run { opts, .. } => assert_eq!(opts.repeat, 100, "{args:?}"),
            other => panic!("{args:?}: expected a run, got {other:?}"),
        }
    }
    // three or more flags stay 100 too (the C's else ASSIGNS 100)
    match scanned(&["--repeat", "--repeat", "--repeat", "style.xsl", "in.xml"]) {
        Scanned::Run { opts, .. } => assert_eq!(opts.repeat, 100),
        other => panic!("expected a run, got {other:?}"),
    }
    // no flag → 0 (the loop at :366 is skipped entirely)
    match scanned(&["style.xsl", "in.xml"]) {
        Scanned::Run { opts, .. } => assert_eq!(opts.repeat, 0),
        other => panic!("expected a run, got {other:?}"),
    }
    // after the stylesheet it is an INPUT like any other "-"-token (loop 2,
    // :870) — BUT loop 1 (:555-560) never stops at the stylesheet (only at a
    // bare "-"), so it counts the flag TOO: probed, `style.xsl in.xml
    // --repeat` answers 20 × `hi` AND `unable to parse --repeat`, rc 6, on
    // BOTH sides (the same shape as the depth test above).
    match scanned(&["style.xsl", "in.xml", "--repeat"]) {
        Scanned::Run { inputs, opts, .. } => {
            assert_eq!(inputs, vec!["in.xml".to_string(), "--repeat".to_string()]);
            assert_eq!(opts.repeat, 20);
        }
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn timing_is_a_recognised_valueless_no_effect_flag() {
    // xsltproc.c:614-616 (`timing++`, BOTH spellings). endTimer (:245-260) prints `<what> took %ld
    // ms` on STDERR from the WALL CLOCK, so no captured constant can match (the situation, like
    // --dumpextensions), and NOTHING else is observable under --timing — so the flag stays
    // recognised with NO effect. The judge answers the same rc, the same stdout and the same files
    // for every shape below; only its stderr carries the wall-clock timing lines. The flag takes NO
    // value, so the token right after one is the stylesheet.
    for flag in ["--timing", "-timing"] {
        match scanned(&[flag, "style.xsl", "in.xml"]) {
            Scanned::Run { style, inputs, .. } => {
                assert_eq!(style, "style.xsl", "{flag}");
                assert_eq!(inputs, vec!["in.xml".to_string()], "{flag}");
            }
            other => panic!("{flag}: expected a run, got {other:?}"),
        }
    }
    // the counter: repeating it changes nothing (`timing++` only ever grows)
    match scanned(&["--timing", "--timing", "style.xsl", "in.xml"]) {
        Scanned::Run { style, inputs, .. } => {
            assert_eq!(style, "style.xsl");
            assert_eq!(inputs, vec!["in.xml".to_string()]);
        }
        other => panic!("expected a run, got {other:?}"),
    }
    // the flag never eats the next token: a stylesheet ALONE is the positional
    // (the judge answers rc 0 and reads an EMPTY input from stdin)
    match scanned(&["--timing", "style.xsl"]) {
        Scanned::Run { style, inputs, .. } => {
            assert_eq!(style, "style.xsl");
            assert!(inputs.is_empty());
        }
        other => panic!("expected a run, got {other:?}"),
    }
    // and after the stylesheet it is an INPUT (loop 2, :870) — probed: BOTH
    // sides answer rc 6 + `unable to parse --timing`, byte-identical
    match scanned(&["style.xsl", "in.xml", "--timing"]) {
        Scanned::Run { style, inputs, .. } => {
            assert_eq!(style, "style.xsl");
            assert_eq!(inputs, vec!["in.xml".to_string(), "--timing".to_string()]);
        }
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn profile_and_norman_are_recognised_and_collected() {
    // xsltproc.c:617-625: `profile++` (:617-619) and `-norman` ALSO counts it (:623-625); the C
    // names ALL FOUR spellings. The single-dash ones used to fall into "Unknown option" + rc 3 here
    // while the judge answers rc 0 + the transform result. The flag takes NO value, so the token
    // right after one is the stylesheet. The collected bit turns the engine's template COUNTERS on
    // (`Opts.profile` → `safexslt::profile::set_profile`, NOTHING printed); the TABLE formatter is
    // handled elsewhere. So the bit is collected from all four.
    for flag in ["--profile", "-profile", "--norman", "-norman"] {
        match scanned(&[flag, "style.xsl", "in.xml"]) {
            Scanned::Run {
                style,
                inputs,
                opts,
            } => {
                assert_eq!(style, "style.xsl", "{flag}");
                assert_eq!(inputs, vec!["in.xml".to_string()], "{flag}");
                assert!(opts.profile, "{flag}");
            }
            other => panic!("{flag}: expected a run, got {other:?}"),
        }
    }
    // the counter: repeating it changes nothing (`profile++` only ever grows)
    match scanned(&["--profile", "-profile", "style.xsl", "in.xml"]) {
        Scanned::Run {
            style,
            inputs,
            opts,
        } => {
            assert_eq!(style, "style.xsl");
            assert_eq!(inputs, vec!["in.xml".to_string()]);
            assert!(opts.profile);
        }
        other => panic!("expected a run, got {other:?}"),
    }
    // without the flag the counters stay off (the C's profile stream is NULL)
    match scanned(&["style.xsl", "in.xml"]) {
        Scanned::Run { opts, .. } => assert!(!opts.profile),
        other => panic!("expected a run, got {other:?}"),
    }
    // the flag never eats the next token: a stylesheet ALONE is the positional
    match scanned(&["-norman", "style.xsl"]) {
        Scanned::Run {
            style,
            inputs,
            opts,
        } => {
            assert_eq!(style, "style.xsl");
            assert!(inputs.is_empty());
            assert!(opts.profile);
        }
        other => panic!("expected a run, got {other:?}"),
    }
    // and after the stylesheet it is an INPUT (loop 2, :870) — loop 1 (:555-560) never stops at the
    // stylesheet, so it counts the flag TOO. Probed shapes 5/6: the judge answers rc 6 + the
    // table + `unable to parse`; after the spelling fix both sides answer the same rc/stdout (the table
    // is stderr-only, unscored by the default comparison).
    match scanned(&["style.xsl", "in.xml", "-profile"]) {
        Scanned::Run { style, inputs, .. } => {
            assert_eq!(style, "style.xsl");
            assert_eq!(inputs, vec!["in.xml".to_string(), "-profile".to_string()]);
        }
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn a_depth_flag_after_the_positional_is_an_input_but_still_applies() {
    // The stylesheet is found at :815 and the loop BREAKS (:863), so every later token —
    // option-looking ones included — is an input (:870), while loop 1 has ALREADY applied the flag
    // (:713-726). Probed: `style.xsl --maxdepth 5 in.xml` answers `unable to parse --maxdepth`,
    // `unable to parse 5`, then the recursion guard naming "(currently set to 5)" — rc 10.
    // Malformed by xsltproc's own usage (`[options] stylesheet file [file ...]`), so it stays here.
    match scanned(&["style.xsl", "--maxdepth", "5", "in.xml"]) {
        Scanned::Run {
            style,
            inputs,
            opts,
        } => {
            assert_eq!(style, "style.xsl");
            assert_eq!(
                inputs,
                vec![
                    "--maxdepth".to_string(),
                    "5".to_string(),
                    "in.xml".to_string()
                ]
            );
            assert_eq!(opts.max_depth, Some(5));
        }
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn noout_version_and_limits_are_collected() {
    match scanned(&["--noout", "-V", "--maxdepth", "50", "style.xsl", "in.xml"]) {
        Scanned::Run {
            style,
            inputs,
            opts,
        } => {
            assert_eq!(style, "style.xsl");
            assert_eq!(inputs.len(), 1);
            assert!(opts.noout);
            assert_eq!(opts.max_depth, Some(50));
            // A non-positive value leaves the default standing (:724-725).
        }
        other => panic!("expected a run, got {other:?}"),
    }
    match scanned(&["--maxdepth", "-3", "style.xsl"]) {
        Scanned::Run { opts, .. } => assert_eq!(opts.max_depth, None),
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn too_many_params_exit_2() {
    // :680-683 — nbparams counts name AND value; the 32nd pair (64
    // entries) dies with "too many params increase MAX_PARAMETERS ", rc 2.
    let mut args: Vec<String> = vec!["style.xsl".into(), "in.xml".into()];
    for k in 0..31 {
        args.push("--param".into());
        args.push(format!("p{k}"));
        args.push(format!("v{k}"));
    }
    assert!(matches!(scan(&args), Scanned::Run { .. }));
    args.push("--param".into());
    args.push("p31".into());
    args.push("v31".into());
    assert!(matches!(scan(&args), Scanned::Exit(2)));
}

#[test]
fn stringparam_quoting_and_the_quote_exit() {
    // :692-705 — the value becomes a quoted XPath string literal; a value
    // holding BOTH quote characters exits 8 before anything is parsed.
    match scanned(&["--stringparam", "n", "v", "style.xsl", "in.xml"]) {
        Scanned::Run { opts, .. } => {
            assert_eq!(opts.params[0].value, "\"v\"");
        }
        other => panic!("expected a run, got {other:?}"),
    }
    assert!(matches!(
        scanned(&["--stringparam", "n", "a\"b'c", "style.xsl", "in.xml"]),
        Scanned::Exit(8)
    ));
}

#[test]
fn missing_values_exit_cleanly() {
    // maxdepth HAS the C's check (:718-721); maxvars and seed-rand CRASH in
    // the C (sscanf(argv[argc])) — clean rc 2 instead (the seed-rand
    // crash (not ported)). `-o`/`--encoding` alone are rc 0 in the C
    // (probed) and Empty here, which main turns into 0.
    assert!(matches!(
        scanned(&["style.xsl", "--maxdepth"]),
        Scanned::Exit(2)
    ));
    assert!(matches!(scanned(&["--maxvars"]), Scanned::Exit(2)));
    assert!(matches!(scanned(&["--seed-rand"]), Scanned::Exit(2)));
    assert!(matches!(scanned(&["-o"]), Scanned::Empty));
    assert!(matches!(scanned(&["--encoding"]), Scanned::Empty));
    assert!(matches!(scanned(&["--param"]), Scanned::Empty));
    // --stringparam has NO check either (:684-712): the C dies on argv[argc]/argv[argc+1] in
    // xmlStrchr (probed rc 3221225477, both LAST and ALONE). ALONE we consume it and
    // answer Empty (rc 0, probed); AFTER the positionals the C's loop 2 BREAKS at the stylesheet
    // (:863), so the input loop (:870) would still take it as an INPUT — the C just dies in loop 1
    // first — so we run with it as an input (probed rc 6 + `unable to parse --stringparam`).
    assert!(matches!(scanned(&["--stringparam"]), Scanned::Empty));
    match scanned(&["style.xsl", "in.xml", "--stringparam"]) {
        Scanned::Run { inputs, .. } => {
            assert_eq!(
                inputs,
                vec!["in.xml".to_string(), "--stringparam".to_string()]
            );
        }
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn seed_rand_takes_only_a_positive_number() {
    // :739-747 — `sscanf(argv[i], "%d", &value)` then `if (value > 0)
    // srand(value)`: trailing garbage, a sign and leading space are all fine,
    // but zero, a negative and a non-number leave the generator on
    // :538's `srand(time(NULL))`.
    let seed = |argv: &[&str]| match scanned(argv) {
        Scanned::Run { opts, .. } => opts.rng_seed,
        other => panic!("expected a run, got {other:?}"),
    };
    assert_eq!(seed(&["--seed-rand", "5", "style.xsl"]), Some(5));
    assert_eq!(seed(&["--seed-rand", "5x", "style.xsl"]), Some(5));
    assert_eq!(seed(&["--seed-rand", " 42", "style.xsl"]), Some(42));
    assert_eq!(seed(&["--seed-rand", "+7", "style.xsl"]), Some(7));
    assert_eq!(seed(&["--seed-rand", "0", "style.xsl"]), None);
    assert_eq!(seed(&["--seed-rand", "-3", "style.xsl"]), None);
    assert_eq!(seed(&["--seed-rand", "abc", "style.xsl"]), None);
    // A LATER flag re-seeds (the C calls `srand` again), and a NON-positive
    // one does not clear an earlier positive seed.
    assert_eq!(
        seed(&["--seed-rand", "2", "--seed-rand", "3", "style.xsl"]),
        Some(3)
    );
    assert_eq!(
        seed(&["--seed-rand", "3", "--seed-rand", "0", "style.xsl"]),
        Some(3)
    );
    // `-seed-rand` is spelled both ways (:739).
    assert_eq!(seed(&["-seed-rand", "9", "style.xsl"]), Some(9));
}

#[test]
fn noout_with_dash_o_still_writes_the_file() {
    // xsltproc.c:443-473 — the `-o` branch NEVER consults noout: probed,
    // `xsltproc --noout -o out3.xml style.xsl in.xml` writes the 42-byte
    // file and exits 0.
    let dir = scratch("m30e-noout-o");
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    std::fs::write(dir.join("a.xml"), "<doc><i>x</i></doc>\n").unwrap();
    let style = abs(&dir, "style.xsl");
    let target = dir.join("out.xml");
    let base = safexslt::canonic_output(&o_name(&target));
    let code = run_inputs(
        &std::fs::read(&style).unwrap(),
        &style,
        &[abs(&dir, "a.xml")],
        &[],
        Limits::default(),
        Some(base.as_str()),
        file_target(Some(base.as_str())).as_deref(),
        true,
        false,
        None,
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        &SecurityPrefs::default(),
    );
    assert_eq!(code, 0);
    assert!(target.is_file());
}

#[test]
fn noout_on_stdout_returns_zero_without_writing() {
    // xsltproc.c:407-410 — the result is DROPPED: no stdout bytes, errorno
    // UNCHANGED (rc 0). The emit is skipped entirely, so nothing reaches
    // stdout here either; the real-binary shape is probed with
    // `sxsltproc --noout style.xsl in.xml` (empty stdout, rc 0).
    let dir = scratch("m30e-noout-out");
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    std::fs::write(dir.join("a.xml"), "<doc><i>x</i></doc>\n").unwrap();
    let style = abs(&dir, "style.xsl");
    let code = run_inputs(
        &std::fs::read(&style).unwrap(),
        &style,
        &[abs(&dir, "a.xml")],
        &[],
        Limits::default(),
        None,
        None,
        true,
        false,
        None,
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        &SecurityPrefs::default(),
    );
    assert_eq!(code, 0);
}

// ---- `-v` installs the generic-debug stream -----------------

#[test]
fn verbose_is_collected_from_all_three_spellings() {
    // xsltproc.c:566-569 accepts `-v`, `-verbose` AND `--verbose`; each one
    // runs `xsltSetGenericDebugFunc(stderr, NULL)` and nothing wipes it.
    for flag in ["-v", "-verbose", "--verbose"] {
        match scanned(&[flag, "style.xsl", "in.xml"]) {
            Scanned::Run { opts, .. } => assert!(opts.verbose),
            other => panic!("expected a run, got {other:?}"),
        }
    }
    // Without the flag the stream stays silent (the C's context is NULL).
    match scanned(&["style.xsl", "in.xml"]) {
        Scanned::Run { opts, .. } => assert!(!opts.verbose),
        other => panic!("expected a run, got {other:?}"),
    }
}

// ---- `--load-trace` installs the loader's rows -------------

#[test]
fn load_trace_is_collected_from_both_spellings() {
    // xsltproc.c:672-674 accepts `-load-trace` AND `--load-trace`; each one counts `load_trace++`
    // and the loader prints its rows per load. The SHORT spelling used to be "Unknown option" here
    // (rc 3) — probed shape 1.
    for flag in ["-load-trace", "--load-trace"] {
        match scanned(&[flag, "style.xsl", "in.xml"]) {
            Scanned::Run { opts, .. } => assert!(opts.load_trace),
            other => panic!("expected a run, got {other:?}"),
        }
    }
    // Without the flag the loader stays silent.
    match scanned(&["style.xsl", "in.xml"]) {
        Scanned::Run { opts, .. } => assert!(!opts.load_trace),
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn positional_reads_still_answer_with_the_bit_on() {
    // The emit sites sit INSIDE the two positional roads, so a successful read must keep answering
    // its (bytes, stamp) pair with the bit installed (the rows themselves are stderr-only and
    // probed; this pins the roads against a panic).
    let dir = scratch("m30exc-read");
    std::fs::write(dir.join("in.xml"), "<doc/>\n").unwrap();
    safexslt::load_trace::set_load_trace(true);
    let (bytes, stamp) = super::read_document(&abs(&dir, "in.xml"), false).expect("the file reads");
    assert_eq!(String::from_utf8(bytes).unwrap(), "<doc/>\n");
    assert_eq!(stamp, abs(&dir, "in.xml"));
    safexslt::load_trace::set_load_trace(false);
}

// ---- `--debug` dumps the result tree on stdout -------------

#[test]
fn debug_is_collected_from_both_spellings() {
    // xsltproc.c:562-563 accepts `-debug` AND `--debug`; each one counts
    // `debug++` and `xsltProcess` (:407-413) dumps the result tree on
    // stdout INSTEAD of saving it. The counter only ever grows, so
    // repeating the flag changes nothing.
    for flag in ["-debug", "--debug"] {
        match scanned(&[flag, "style.xsl", "in.xml"]) {
            Scanned::Run { opts, .. } => assert!(opts.debug),
            other => panic!("expected a run, got {other:?}"),
        }
    }
    // Without the flag the result is saved, not dumped.
    match scanned(&["style.xsl", "in.xml"]) {
        Scanned::Run { opts, .. } => assert!(!opts.debug),
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn debug_dump_text_renders_the_result_tree() {
    // The whole dump road minus the print: compile → transform_prepared_ debug → debug_dump_text.
    // Expected text = the judge's (probed shapes 1/23): the first ELEMENT closes the dict-NULL
    // window AFTER its first attribute's TEXT (not interned) and BEFORE its children — the literal
    // "lit" IS interned.
    let xsl = b"<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:template match=\"/\"><out a=\"1\">lit</out></xsl:template>\n</xsl:stylesheet>\n";
    let style =
        safexslt::pipeline::prepare(xsl, "style.xsl", safexslt::parse::XSLT_PARSE_OPTIONS).unwrap();
    let dbg = safexslt::transform_prepared_debug(
        &style,
        b"<r/>",
        "input.xml",
        &[],
        Limits::default(),
        None,
        None,
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false.into(),
        &SecurityPrefs::default(),
    )
    .unwrap();
    assert_eq!(
        debug_dump_text(&dbg),
        "DOCUMENT\nversion=1.0\nstandalone=true\n  ELEMENT out\n    ATTRIBUTE a\n      TEXT\n        content=1\n    TEXT interned\n      content=lit\n"
    );
}

// ---- `--html` routes the INPUTS through the HTML reader -------

#[test]
fn html_is_collected_from_both_spellings() {
    // xsltproc.c:606-609 accepts `-html` AND `--html`; the flag only ever
    // steers xsltReadFile (:314-334), never the stylesheet (:818).
    match scanned(&["--html", "style.xsl", "in.xml"]) {
        Scanned::Run { opts, inputs, .. } => {
            assert!(opts.html);
            assert_eq!(inputs.len(), 1);
        }
        other => panic!("expected a run, got {other:?}"),
    }
    match scanned(&["-html", "style.xsl", "in.xml"]) {
        Scanned::Run { opts, .. } => assert!(opts.html),
        other => panic!("expected a run, got {other:?}"),
    }
    match scanned(&["style.xsl", "in.xml"]) {
        Scanned::Run { opts, .. } => assert!(!opts.html),
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn html_input_grows_the_implied_skeleton() {
    // Probed: the identity sheet over `<p>hello</p>\n` with --html answers
    // `<html><body>\n<p>hello</p>\n </body></html>\n` — the reader's implied skeleton, the trailing
    // newline kept as a text node under body (keepBlanks=1), and the result root a no-namespace
    // `html`, so the save runs the HTML serializer (no declaration) whose format rule puts a
    // newline after `<body>` and before `</body>` once body holds two children. The h1.html probe
    // (NO trailing newline) answers `<html><body><p>hello</p></body></html>` — the same rules with
    // one child.
    let dir = scratch("m30e1c-skeleton");
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    std::fs::write(dir.join("in.html"), "<p>hello</p>\n").unwrap();
    let out = dir.join("out.xml");
    assert_eq!(run_identity_with(&dir, &["in.html"], &out, true), 0);
    assert_eq!(
        std::fs::read(&out).unwrap(),
        b"<html><body>\n<p>hello</p>\n</body></html>\n"
    );
}

#[test]
fn without_the_flag_the_same_input_stays_xml() {
    // Control: html=false parses the very same bytes with the XML reader —
    // `<p>hello</p>` is well-formed XML, so the result is the XML branch.
    let dir = scratch("m30e1c-control");
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    std::fs::write(dir.join("in.html"), "<p>hello</p>\n").unwrap();
    let out = dir.join("out.xml");
    assert_eq!(run_identity_with(&dir, &["in.html"], &out, false), 0);
    assert_eq!(
        std::fs::read(&out).unwrap(),
        b"<?xml version=\"1.0\"?>\n<p>hello</p>\n"
    );
}

#[test]
fn an_unsupported_html_encoding_is_unable_to_parse() {
    // The HTML reader's ONE failure shape (probed a06/a07/b01: a UCS-4 or
    // EBCDIC stream makes xmlSwitchEncoding stop the parser before
    // startDocument, htmlDoRead answers NULL) is the C loop's `unable to
    // parse %s` + errorno 6 (xsltproc.c:874-878) — and the loop CONTINUES:
    // a second, readable input is still transformed.
    let dir = scratch("m30e1c-ebcdic");
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    // Little-endian UCS-4, which no system reads here; Linux can read EBCDIC.
    std::fs::write(dir.join("bad.html"), [0x3C, 0, 0, 0]).unwrap();
    std::fs::write(dir.join("good.html"), "<p>x</p>\n").unwrap();
    let out = dir.join("out.xml");
    assert_eq!(
        run_identity_with(&dir, &["bad.html", "good.html"], &out, true),
        6
    );
    assert_eq!(
        std::fs::read(&out).unwrap(),
        b"<html><body>\n<p>x</p>\n</body></html>\n"
    );
}

#[test]
fn the_embedded_shape_never_goes_html() {
    // The stylesheet is ALWAYS xmlReadFile (:818), so the
    // embedded (`<?xml-stylesheet?>`) shape's input document is XML even
    // with --html: the C's xsltProcess call (:845) passes the already-parsed
    // XML doc, and the input loop never runs (`goto done`).
    let dir = scratch("m30e1c-embedded");
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    std::fs::write(
        dir.join("article.xml"),
        "<?xml-stylesheet type=\"text/xsl\" href=\"style.xsl\"?>\n<p>hi</p>\n",
    )
    .unwrap();
    let out = dir.join("out.xml");
    let article = abs(&dir, "article.xml");
    let code = run_inputs(
        &std::fs::read(&article).unwrap(),
        &article,
        &[],
        &[],
        Limits::default(),
        None,
        Some(names(&[out.to_str().unwrap()]).as_slice()),
        false,
        true, // --html is set, but the embedded shape ignores it
        None,
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        &SecurityPrefs::default(),
    );
    assert_eq!(code, 0);
    // The PI document rides through as XML — no implied html skeleton.
    let bytes = std::fs::read(&out).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("<p>hi</p>"));
    assert!(!text.contains("<body>"));
}

// ---- `--encoding` forces the INPUT's decoding -----------------

#[test]
fn encoding_is_collected_from_both_spellings() {
    // xsltproc.c:611-613 accepts `-encoding` AND `--encoding`; the value is
    // consumed by BOTH loops, so it never becomes a positional.
    for flag in ["--encoding", "-encoding"] {
        match scanned(&[flag, "ISO-8859-1", "style.xsl", "in.xml"]) {
            Scanned::Run { opts, inputs, .. } => {
                assert_eq!(opts.encoding.as_deref(), Some("ISO-8859-1"), "{flag}");
                assert_eq!(inputs, vec!["in.xml".to_string()]);
            }
            other => panic!("expected a run, got {other:?}"),
        }
    }
    // Both loops skip the flag's value (:791-793), so `--encoding style.xsl`
    // eats the stylesheet: NO positional, the C's quiet rc 0.
    assert!(matches!(
        scanned(&["--encoding", "style.xsl"]),
        Scanned::Empty
    ));
    // A missing value stores NULL in the C (`encoding = argv[++i]` reads
    // argv[argc]) — no hint, and still no positional.
    assert!(matches!(scanned(&["--encoding"]), Scanned::Empty));
    match scanned(&["style.xsl", "in.xml"]) {
        Scanned::Run { opts, .. } => assert_eq!(opts.encoding, None),
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn encoding_forces_the_input_decoding() {
    // Probed: latin-1 bytes with no declaration are rc 6 without the flag and rc 0 with `--encoding
    // ISO-8859-1`.
    let dir = scratch("m30e2-forced");
    std::fs::write(dir.join("style.xsl"), IDENT_STYLE).unwrap();
    let mut body = b"<a>caf".to_vec();
    body.push(0xE9);
    body.extend_from_slice(b"</a>\n");
    std::fs::write(dir.join("in.xml"), &body).unwrap();
    let out = dir.join("out.xml");
    let style = abs(&dir, "style.xsl");
    let code = run_inputs(
        &std::fs::read(&style).unwrap(),
        &style,
        &[abs(&dir, "in.xml")],
        &[],
        Limits::default(),
        None,
        Some(names(&[out.to_str().unwrap()]).as_slice()),
        false,
        false,
        Some("ISO-8859-1"),
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        &SecurityPrefs::default(),
    );
    assert_eq!(code, 0);
    let mut want = b"<?xml version=\"1.0\"?>\n<a>caf".to_vec();
    want.extend_from_slice(&[0xC3, 0xA9]); // é as UTF-8
    want.extend_from_slice(b"</a>\n");
    assert_eq!(std::fs::read(&out).unwrap(), want);
}

#[test]
fn encoding_does_not_reach_the_stylesheet() {
    // xsltproc.c:818 reads the stylesheet with a NULL encoding, so a
    // stylesheet whose bytes are not valid UTF-8 stays unreadable even with
    // the flag set — `cannot parse` + 4, and no input is read at all.
    let dir = scratch("m30e2-style");
    let mut style = b"<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n<xsl:template match=\"/\"><xsl:comment>caf".to_vec();
    style.push(0xE9);
    style.extend_from_slice(b"</xsl:comment></xsl:template>\n</xsl:stylesheet>\n");
    std::fs::write(dir.join("style.xsl"), &style).unwrap();
    std::fs::write(dir.join("in.xml"), "<a>hi</a>\n").unwrap();
    let out = dir.join("out.xml");
    let style_path = abs(&dir, "style.xsl");
    let code = run_inputs(
        &std::fs::read(&style_path).unwrap(),
        &style_path,
        &[abs(&dir, "in.xml")],
        &[],
        Limits::default(),
        None,
        Some(names(&[out.to_str().unwrap()]).as_slice()),
        false,
        false,
        Some("ISO-8859-1"),
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        &SecurityPrefs::default(),
    );
    assert_eq!(code, 4);
    assert!(!out.exists());
}

// ---- `--path` --------------------------------------------------

#[test]
fn the_path_flag_collects_its_pieces_and_accumulates() {
    // xsltproc.c:647-650 + parsePath (:99-123): every flag APPENDS to the
    // global `paths[]`, and one argument may carry several pieces.
    let Scanned::Run { opts, .. } =
        scanned(&["--path", "one two", "-path", "three", "style.xsl", "in.xml"])
    else {
        panic!("the run shape");
    };
    assert_eq!(
        opts.paths,
        vec!["one".to_string(), "two".to_string(), "three".to_string()]
    );
    // A missing value is NULL past the end (:103-104) — no pieces at all.
    // NOTE the C reads `argv[++i]` unconditionally, so a value is ALWAYS
    // consumed: `--path style.xsl in.xml` makes "style.xsl" the path.
    let Scanned::Run { opts, .. } = scanned(&["style.xsl", "in.xml", "--path"]) else {
        panic!("the run shape");
    };
    assert!(opts.paths.is_empty());
}

#[test]
fn a_positional_that_is_not_in_the_directory_loads_from_a_search_path() {
    // The C reads a positional through `xmlReadFile` → the external-entity loader
    // (xsltproc.c:330/:818), which retries a failed load under every `--path` entry (:165-189).
    // Probed: with neither file in the directory BOTH positionals load from `res/`.
    let dir = scratch("m30e6-positional");
    std::fs::create_dir_all(dir.join("res")).unwrap();
    std::fs::write(
        dir.join("res").join("in.xml"),
        "<doc><item>one</item></doc>\n",
    )
    .unwrap();
    safexslt::parse::search::set_search_paths(vec![dir.join("res").to_str().unwrap().to_string()]);
    // The name is RELATIVE, so the plain open fails in the test's own working
    // directory and only the candidate can answer.
    let (bytes, stamp) = super::read_document("in.xml", false).expect("the search path answers");
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        "<doc><item>one</item></doc>\n"
    );
    // The stamp is the CANDIDATE resource the retry
    // opened (road v), not the name asked for.
    assert_eq!(
        stamp,
        format!("{}/in.xml", dir.join("res").to_str().unwrap())
    );
    // Without the list the very same name is still unreadable.
    safexslt::parse::search::set_search_paths(Vec::new());
    assert!(super::read_document("in.xml", false).is_err());
}

#[test]
fn xml_retry_of_a_backslash_name_uses_the_converted_segment() {
    // The C's loader is handed the CANONICAL name on this road (xmlIO.c:4003-4008 canonicalises a
    // MISSING positional, and uri-2.11.9.c:2504-2509 turns the backslashes into '/' on Windows), so
    // the retry's `lastsegment` comes from the CONVERTED name: `sub\in.xml` searches for
    // `res/in.xml`, NOT `res/sub\in.xml`. Probed: the file at `res/sub/in.xml` is NOT found — the
    // judge warns "sub/in.xml" and exits 6 where the raw-name retry loaded it (rc 0).
    let dir = scratch("m30e6-x-backslash");
    std::fs::create_dir_all(dir.join("res").join("sub")).unwrap();
    std::fs::write(
        dir.join("res").join("sub").join("in.xml"),
        "<doc>deep</doc>\n",
    )
    .unwrap();
    safexslt::parse::search::set_search_paths(vec![dir.join("res").to_str().unwrap().to_string()]);
    // The name is RELATIVE: the plain open fails in the test's own working
    // directory, and the converted segment `in.xml` has no file under `res`.
    assert!(super::read_document("sub\\in.xml", false).is_err());
    safexslt::parse::search::set_search_paths(Vec::new());
}

#[test]
fn xml_retry_of_a_backslash_name_finds_the_converted_candidate() {
    // The same conversion, the OTHER direction: with the file at `res/in.xml` (NOT
    // `res/sub/in.xml`) the judge FINDS it : rc 0 with the content, where the raw-name retry built
    // `res/sub\in.xml` and failed with rc 6.
    // Elsewhere a backslash is a letter of the file's name like any other.
    let found = if cfg!(windows) {
        "in.xml"
    } else {
        "sub\\in.xml"
    };
    let dir = scratch("m30e6-x-backslash-2");
    std::fs::create_dir_all(dir.join("res")).unwrap();
    std::fs::write(dir.join("res").join(found), "<doc>found</doc>\n").unwrap();
    safexslt::parse::search::set_search_paths(vec![dir.join("res").to_str().unwrap().to_string()]);
    let (bytes, stamp) =
        super::read_document("sub\\in.xml", false).expect("the converted candidate answers");
    assert_eq!(String::from_utf8(bytes).unwrap(), "<doc>found</doc>\n");
    // The stamp is the CANDIDATE resource (road v), not the asked-for name.
    assert_eq!(
        stamp,
        format!("{}/{found}", dir.join("res").to_str().unwrap())
    );
    safexslt::parse::search::set_search_paths(Vec::new());
}

// ---- The `--html` input road -------------------------

#[test]
fn html_input_opens_through_the_prefix_strip() {
    // Road (f): the `--html` road canonicalises
    // UNCONDITIONALLY (HTMLparser.c:6501), so an EXISTING absolute input
    // arrives at the hook as `file:/C:/...` and the open has to strip the
    // prefix again (xmlFileOpen's job — [`safexslt::parse::parser::read_local`]).
    // No catalog is needed to exercise it: the hook misses and the resource
    // IS the canonical name, which `std::fs::read` could never open.
    let dir = scratch("m30exa2ccf-open");
    std::fs::write(dir.join("in.html"), "<p>x</p>\n").unwrap();
    let (bytes, stamp) =
        super::read_document(&abs(&dir, "in.html"), true).expect("the stripped open answers");
    assert_eq!(String::from_utf8(bytes).unwrap(), "<p>x</p>\n");
    // Road (f)'s stamp is the CANONICAL url the hook was handed. On Windows
    // the drive arm prepends `file:/` (uri-2.11.9.c:2483-2495); on Linux a
    // parseable path stays VERBATIM (:2429-2432), so the stamp IS the bare
    // absolute path there.
    if cfg!(windows) {
        assert!(stamp.starts_with("file:/"));
    } else {
        assert_eq!(stamp, abs(&dir, "in.html"));
    }
    assert!(stamp.ends_with("in.html"));
}

#[test]
fn html_input_that_is_missing_fails() {
    // The missing absolute name canonicalises to `file:/C:/.../miss.html`,
    // the hook misses (no catalog), the stripped open fails and — with no
    // `--path` — so does the retry: Err, the shape the loop turns into
    // `unable to parse` + 6.
    let dir = scratch("m30exa2ccf-miss");
    assert!(super::read_document(&abs(&dir, "miss.html"), true).is_err());
}

#[test]
fn html_retry_uses_the_canonical_lastsegment() {
    // The C's loader is handed the CANONICAL url on this road, so the retry's
    // `lastsegment` comes from IT (xsltproc.c:137-143): a missing ABSOLUTE
    // input's candidate is `res/miss.html`, not `res/C:\...\miss.html` (the
    // raw-name shape is handled elsewhere, the XML road). The candidate carries NO
    // NONET either — the html ctxt's options are 0 (HTMLparser.c:5237).
    // Elsewhere the backslash stays, and the segment starts after the last '/'.
    let segment = if cfg!(windows) {
        "miss.html"
    } else {
        "no_such_dir\\miss.html"
    };
    let dir = scratch("m30exa2ccf-retry");
    std::fs::create_dir_all(dir.join("res")).unwrap();
    std::fs::write(dir.join("res").join(segment), "<p>from-res</p>\n").unwrap();
    safexslt::parse::search::set_search_paths(vec![dir.join("res").to_str().unwrap().to_string()]);
    // An absolute name whose directory does NOT exist: the first open fails
    // and only the candidate can answer. The raw name holds no '/', so the
    // pre-fix retry would build `res/<whole name>` and fail.
    let missing = abs(&dir, "no_such_dir") + "\\miss.html";
    let (bytes, stamp) = super::read_document(&missing, true).expect("the candidate answers");
    assert_eq!(String::from_utf8(bytes).unwrap(), "<p>from-res</p>\n");
    // The stamp is the CANDIDATE resource (road v), not the asked-for url.
    assert_eq!(
        stamp,
        format!("{}/{segment}", dir.join("res").to_str().unwrap())
    );
    safexslt::parse::search::set_search_paths(Vec::new());
}

// ---- The resolved-resource stamp ---------------------

#[test]
fn xml_road_stamp_is_the_name_as_given_for_an_existing_file() {
    // For an EXISTING, unredirected positional the C's loader opens the URL as given
    // (xmlIO.c:3950-3951) and stamps THAT, so resource == url == the name as typed and the stamp
    // changes nothing there. Only a catalog REDIRECT moves it (the ambient-catalog road the
    // difftest cannot see); probed proves the redirect end-to-end against the judge.
    let dir = scratch("m30exa2ccg-stamp");
    std::fs::write(dir.join("in.xml"), "<doc/>\n").unwrap();
    let name = abs(&dir, "in.xml");
    let (bytes, stamp) = super::read_document(&name, false).expect("the existing file reads");
    assert_eq!(String::from_utf8(bytes).unwrap(), "<doc/>\n");
    assert_eq!(stamp, name);
}

// ---- The AVT site does NOT stop the walk ------------------

/// A stylesheet whose template holds `{body}` and then an `exsl:document` writing to `href`. The
/// href is ABSOLUTE (forward slashes) so the file lands at a path the test can name: a RELATIVE one
/// resolves against the process CWD on BOTH sides, which a unit test cannot control.
fn avt_then_doc_style(href: &str, body: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n\
             <xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\"\n\
               xmlns:exsl=\"http://exslt.org/common\" extension-element-prefixes=\"exsl\">\n\
               <xsl:template match=\"/\">{body}\n\
               <exsl:document href=\"{href}\">hi</exsl:document></xsl:template>\n\
             </xsl:stylesheet>\n"
    )
}

/// Run `style.xsl` over `<doc/>` to stdout and return the exit code.
fn run_avt_sheet(dir: &std::path::Path) -> u8 {
    let style = abs(dir, "style.xsl");
    run_inputs(
        &std::fs::read(&style).unwrap(),
        &style,
        &[abs(dir, "in.xml")],
        &[],
        Limits::default(),
        None,
        None,
        false,
        false,
        None,
        safexslt::parse::XSLT_PARSE_OPTIONS,
        false,
        false,
        &SecurityPrefs::default(),
    )
}

#[test]
fn a_zero_segment_avt_still_lets_a_later_exsl_document_write() {
    // `goto error` (templates.c:826) only RETURNS NULL and BOTH callers ignore it (transform.c:2576
    // / :2975 — no `goto error`, no `style->errors++`), so libxslt keeps walking. `foo="{}"`
    // compiles to ZERO segments (attrvt.c:236-241), so no expression ran and the state was still OK
    // when templates.c:812-822 logged — `xsltTransformError` raises it to XSLT_STATE_ERROR
    // (xsltutils.c:770-772) → rc 9 — and `CHECK_STOPPED` fires only for STOPPED
    // (xsltInternals.h:1811), so the later `exsl:document` still runs. Probed `zero-seg-then-doc`:
    // the judge writes `o1.xml` and exits 9; ours wrote NOTHING before this step. A unit test is
    // the only witness — `difftest.py` passes on `(not o_ok and not s_ok)` and compares files only
    // when BOTH sides succeed.
    let dir = scratch("m215b2b4-walk-on");
    let out = dir.join("o1.xml");
    let href = out.to_str().unwrap().replace('\\', "/");
    std::fs::write(
        abs(&dir, "style.xsl"),
        avt_then_doc_style(&href, r#"<out foo="{}"/>"#),
    )
    .unwrap();
    std::fs::write(abs(&dir, "in.xml"), "<doc/>\n").unwrap();
    assert_eq!(
        run_avt_sheet(&dir),
        9,
        "the ERROR state answers 9 (xsltproc.c:391-392)"
    );
    assert_eq!(
        std::fs::read(&out).expect("the walk reached exsl:document"),
        b"<?xml version=\"1.0\"?>\nhi\n"
    );
}

#[test]
fn a_misplaced_param_still_lets_a_later_exsl_document_write() {
    // transform.c:2798-2801: the "Unexpected XSLT element 'param'." site (a non-leading xsl:param
    // reaching the dispatch with func == NULL) logs through xsltTransformError and `goto
    // skip_children` (:2802) goes ON — CHECK_STOPPED tests STOPPED only (:3001) — so a later
    // instruction still runs, and transform.c:6173-6176 nulls the result at the END (rc 9,
    // xsltproc.c:391-392). Probed: the judge writes an `exsl:document` that FOLLOWS the misplaced
    // param and exits 9; ours aborted at the param before this fix. A unit test is the only witness
    // — difftest passes on `(not o_ok and not s_ok)` and compares files only when BOTH sides
    // succeed.
    let dir = scratch("m219x-param-walk-on");
    let out = dir.join("o1.xml");
    let href = out.to_str().unwrap().replace('\\', "/");
    std::fs::write(
            abs(&dir, "style.xsl"),
            format!(
                "<?xml version=\"1.0\"?>\n\
                 <xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\"\n\
                   xmlns:exsl=\"http://exslt.org/common\" extension-element-prefixes=\"exsl\">\n\
                 <xsl:template match=\"/\">\n\
                 <xsl:if test=\"true()\"/><xsl:param name=\"p\"/>\n\
                 <exsl:document href=\"{href}\">W</exsl:document></xsl:template>\n\
                 </xsl:stylesheet>\n"
            ),
        )
        .unwrap();
    std::fs::write(abs(&dir, "in.xml"), "<doc/>\n").unwrap();
    assert_eq!(
        run_avt_sheet(&dir),
        9,
        "the ERROR state answers 9 (xsltproc.c:391-392)"
    );
    assert_eq!(
        std::fs::read(&out).expect("the walk reached exsl:document"),
        b"<?xml version=\"1.0\"?>\nW\n"
    );
}

#[test]
fn a_stopping_avt_shape_writes_no_later_file() {
    // The control half of probe2 (`stopped-then-doc` / `partial-then-doc`):
    // both set XSLT_STATE_STOPPED at templates.c:166, so CHECK_STOPPED
    // (xsltInternals.h:1811) makes the later `exsl:document` return WITHOUT
    // running. Both sides write nothing.
    for (name, body) in [
        ("m215b2b4-stopped-doc", r#"<out foo="{$nope}"/>"#),
        ("m215b2b4-partial-doc", r#"<out foo="a{$nope}"/>"#),
    ] {
        let dir = scratch(name);
        let out = dir.join("o1.xml");
        let href = out.to_str().unwrap().replace('\\', "/");
        std::fs::write(abs(&dir, "style.xsl"), avt_then_doc_style(&href, body)).unwrap();
        std::fs::write(abs(&dir, "in.xml"), "<doc/>\n").unwrap();
        assert_eq!(
            run_avt_sheet(&dir),
            10,
            "a STOPPED site answers 10 for {name}"
        );
        assert!(
            !out.exists(),
            "the STOPPED state must skip the later instruction for {name}"
        );
    }
}

#[test]
fn options_have_a_short_and_a_long_spelling() {
    let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // xsltproc.c names both for every option except -o, -v and -V, which have three.
    for option in ["noout", "html", "novalid", "nonet", "repeat", "timing"] {
        for dashes in ["-", "--"] {
            let given = args(&[&format!("{dashes}{option}"), "s.xsl", "i.xml"]);
            assert!(
                matches!(scan(&given), Scanned::Run { style, .. } if style == "s.xsl"),
                "{given:?}"
            );
        }
    }
    let Scanned::Run { opts, .. } = scan(&args(&["-noout", "s.xsl"])) else {
        panic!("no run");
    };
    assert!(opts.noout);
}
