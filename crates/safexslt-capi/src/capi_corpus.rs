//! The long-build soak in short: the real DocBook and yelp corpora run through
//! the C library again and again, the serialized output compared each round.
//!
//! This is the program a long soak runs — here it is tried briefly (a few rounds,
//! fast enough for the gate); the hours-long run (`harness/linux/run.sh soak`) drives
//! the same road. It answers the question a repeated build has to answer: does one
//! stylesheet, parsed once and applied over and over, keep producing the SAME
//! bytes? A stylesheet whose output drifts between rounds (a cache that leaks, a
//! node-set that mutates, a generate-id that rides a freed address) fails here.
//!
//! The corpora are fetched into `third_party/corpus` (DocBook XSL 1.79, yelp-xsl)
//! with their sample documents in `harness/corpus/docs`; when they are absent the
//! tests skip rather than fail, so a checkout without the corpora stays green.
//!
//! Two facts the rounds depend on, both read out of the corpora themselves:
//! * **DocBook's `generate-id()` is a memory address.** Its `common.xsl` switches
//!   to consistent ids only when `generate.consistent.ids != 0`, so every round
//!   passes that param — without it the ids ride node addresses and the output
//!   drifts between parses. (The differential corpus passes the same param for the
//!   same reason.)
//! * **yelp's domain file is not in the corpus.** `yelp-xsl.xml` ships only as a
//!   `.in` template, so the yelp stylesheets load nothing and produce an EMPTY
//!   result — the real xsltproc does the same (probed), so the empty output is the
//!   faithful shape, not a gap. The rounds still compare it: stable-empty is the
//!   answer for those stylesheets.

use std::ffi::{CString, c_char};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use safexslt::parse::{XSLT_PARSE_OPTIONS, parse_at};

use crate::apply::apply_stylesheets;
use crate::copyout::copy_out;
use crate::libxml2::{XmlChar, xmlFree, xmlFreeDoc};
use crate::save::save_result_to_string;
use crate::stylesheet::{free_stylesheet, parse_stylesheet_file};

/// How many times each case is transformed. Small enough for the gate, enough to
/// catch a round-to-round drift.
const ROUNDS: usize = 3;

/// How many live libxml2 blocks the memory road may gain between its first and
/// last round before it counts as growth. The DocBook road balances to flat (it
/// allocates and frees the same blocks every round), so this is only a margin for
/// libxml2's own lazy structures; a real leak — hundreds of blocks per round — is
/// far above it and fails.
const MEMORY_GROWTH_TOLERANCE: isize = 1000;

/// The repository root, from this crate's manifest directory (two levels up).
fn repo_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| manifest.to_path_buf())
}

/// Run one (stylesheet, document) pair through the C library `rounds` times and
/// answer the serialized output of every round.
///
/// The stylesheet is parsed once per round (a fresh parse each time, the way a
/// host that recompiles per request would), the input is re-parsed and copied out
/// each round, and each round's result is saved to a string. The `generate
/// .consistent.ids` param is passed so DocBook's ids stay deterministic.
///
/// Panics on a NULL stylesheet, a failed apply or a failed save — a corpus case
/// that does not run is a failure, not a skip (only a missing corpus skips).
fn run_rounds(root: &Path, xsl_rel: &str, doc_rel: &str, rounds: usize) -> Vec<Vec<u8>> {
    // The corpora are real DocBook/yelp stylesheets that call EXSLT, and the C
    // library answers an EXSLT name only after a host registered its module — so
    // this soak fills the registry the way a host does after `exsltRegisterAll`,
    // or every EXSLT call goes dark and the apply answers NULL. Idempotent.
    crate::extreg::register_all_exslt();
    // libxml2's allocator is process-global and the memcount tests install a
    // counting allocator over it, so this libxml2 run holds the test lock: it must
    // not overlap a run that has the counter installed (its blocks would ride the
    // count) nor have one installed over it. TEST_LOCK before CWD_LOCK, the same
    // order the memory road takes.
    let _tlock = crate::apply::tests::lock();
    let _lock = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let xsl = root.join(xsl_rel);
    let doc = root.join(doc_rel);
    // The chunking DocBook stylesheets write their `xsl:result-document` chapters
    // to RELATIVE hrefs, which land in the process's working directory. Under
    // `cargo test` that is the crate root — inside the source tree the Linux leg's
    // rsync copies concurrently (the gate runs it as a background thread), so a
    // chunk file created and removed here can vanish mid-transfer and fail the
    // rsync (its exit 24). Run the rounds from a throwaway temp directory instead:
    // the inputs are absolute paths, the chunks land in the temp dir, and the
    // source tree is never written.
    let work = std::env::temp_dir().join(format!("safexslt-corpus-soak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).expect("the corpus work dir is created");
    // The cwd switch is process-global, so restore it even if a round panics — a
    // failed soak must never leave the process inside the temp dir afterwards.
    let _restore = RestoreCwd(std::env::current_dir().expect("the working directory is readable"));
    std::env::set_current_dir(&work).expect("the cwd switches to the work dir");
    let mut outputs = Vec::with_capacity(rounds);
    for _ in 0..rounds {
        outputs.push(transform_once(&xsl, &doc));
    }
    drop(_restore);
    let _ = std::fs::remove_dir_all(&work);
    outputs
}

/// Runs `rounds` rounds of the road, reading the number of LIVE libxml2 blocks
/// after each one. This is the memory road the hours-without-growth question
/// watches: a stylesheet that keeps L blocks per round grows the counter by L
/// each round, while a balanced one stays flat. Here it runs briefly (a few
/// rounds, fast enough for the gate); the long run drives the same
/// road with the same counter.
///
/// The counting allocator is process-global, so the test lock is held (no other
/// libxml2 work runs while it is installed) and the cwd lock is held (the
/// chunking stylesheets write their chapters to the cwd). The `Counting` guard
/// restores libxml2's allocator on the way out, even if a round panics.
fn run_rounds_with_memory(root: &Path, xsl_rel: &str, doc_rel: &str, rounds: usize) -> Vec<isize> {
    // Register EXSLT before the counting allocator goes in, so the registration's
    // own Rust allocations are not counted and every EXSLT call the rounds make is
    // answered (an unregistered module would make the apply answer NULL).
    crate::extreg::register_all_exslt();
    let _tlock = crate::apply::tests::lock();
    let _clock = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let xsl = root.join(xsl_rel);
    let doc = root.join(doc_rel);
    let work = std::env::temp_dir().join(format!("safexslt-corpus-soak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).expect("the corpus work dir is created");
    let _restore = RestoreCwd(std::env::current_dir().expect("the working directory is readable"));
    std::env::set_current_dir(&work).expect("the cwd switches to the work dir");
    let _counting = crate::memcount::Counting::install();
    let mut counters = Vec::with_capacity(rounds);
    for _ in 0..rounds {
        transform_once(&xsl, &doc);
        counters.push(crate::memcount::live());
    }
    drop(_restore);
    let _ = std::fs::remove_dir_all(&work);
    counters
}

/// Serializes the corpus soak tests: each switches the process working directory,
/// which is global state, so two of them must not run at once.
static CWD_LOCK: Mutex<()> = Mutex::new(());

/// Restores the process working directory when dropped, so a panic inside the
/// rounds never leaves the process parked in the temp directory.
struct RestoreCwd(PathBuf);

impl Drop for RestoreCwd {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.0);
    }
}

/// One parse → apply → save cycle, answering the serialized result bytes.
fn transform_once(xsl: &Path, doc: &Path) -> Vec<u8> {
    // The stylesheet path is handed to the C ABI as a NUL-terminated string; the
    // include/import hrefs resolve against it, so it must use forward slashes on
    // Windows (the engine's URI road reads them as URIs).
    let name = CString::new(xsl.to_string_lossy().replace('\\', "/").into_bytes())
        .expect("stylesheet path has no NUL");
    // SAFETY: `name` is a live NUL-terminated path for the whole call; on success
    // the stylesheet takes its internal document and `free_stylesheet` returns it.
    let style = unsafe { parse_stylesheet_file(name.as_ptr() as *const XmlChar) };
    assert!(
        !style.is_null(),
        "the stylesheet did not compile: {}",
        xsl.display()
    );

    let bytes = std::fs::read(doc).expect("the corpus document is readable");
    let arena = parse_at(&bytes, Some(&doc.to_string_lossy()), XSLT_PARSE_OPTIONS)
        .expect("the corpus document parses");
    let out = unsafe { copy_out(&arena, None) }.expect("copy-out builds a host document");
    let host = out.doc();

    // The consistent-ids param, the XPath road: name and value are NUL-terminated
    // C strings, the array NULL-terminated at an even index (variables.c:1685).
    let p_name = CString::new("generate.consistent.ids").expect("no NUL in the param name");
    let p_value = CString::new("1").expect("no NUL in the param value");
    let params: [*const c_char; 3] = [p_name.as_ptr(), p_value.as_ptr(), core::ptr::null()];

    // SAFETY: `style` is a live mirror, `host` a live document the caller keeps,
    // `params` a live NULL-terminated array; the returned document is the caller's.
    let result = unsafe { apply_stylesheets(style, host, params.as_ptr()) };
    assert!(!result.is_null(), "the apply answered NULL");

    let mut txt: *mut XmlChar = core::ptr::null_mut();
    let mut len: i32 = 0;
    // SAFETY: the out-parameters are live writable slots; `result`/`style` live.
    let rc = unsafe { save_result_to_string(&mut txt, &mut len, result, style) };
    assert_eq!(rc, 0, "the save failed");
    let bytes = if txt.is_null() {
        Vec::new()
    } else {
        // SAFETY: the buffer is NUL-terminated for `len` bytes; copy them out.
        unsafe { std::slice::from_raw_parts(txt as *const u8, len as usize).to_vec() }
    };

    // SAFETY: every pointer below is the caller's and live; free in the reverse
    // order of creation.
    unsafe {
        if !txt.is_null() {
            xmlFree(txt.cast::<core::ffi::c_void>());
        }
        xmlFreeDoc(result);
        xmlFreeDoc(host);
        free_stylesheet(style);
    }
    bytes
}

/// The DocBook corpora produce real output and must keep it byte-identical across
/// rounds. `html/docbook.xsl` over `book.xml` and `xhtml/docbook.xsl` over
/// `article.xml` are the two shapes the differential corpus exercises.
#[test]
fn docbook_repeated_build_is_stable() {
    let root = repo_root();
    let cases: &[(&str, &str)] = &[
        (
            "third_party/corpus/docbook/html/docbook.xsl",
            "harness/corpus/docs/book.xml",
        ),
        (
            "third_party/corpus/docbook/xhtml/docbook.xsl",
            "harness/corpus/docs/article.xml",
        ),
    ];
    for &(xsl, doc) in cases {
        if !root.join(xsl).exists() || !root.join(doc).exists() {
            eprintln!("skip: corpus absent ({})", xsl);
            continue;
        }
        let rounds = run_rounds(&root, xsl, doc, ROUNDS);
        assert!(!rounds[0].is_empty(), "DocBook must produce output: {xsl}");
        for (i, out) in rounds.iter().enumerate().skip(1) {
            assert_eq!(
                rounds[0], *out,
                "DocBook output drifted on round {i} of {xsl}"
            );
        }
    }
}

/// The yelp stylesheets load no domain file (it ships only as a `.in` template),
/// so they produce an EMPTY result — the real xsltproc does the same. The rounds
/// still compare it: stable-empty is the faithful answer for those stylesheets.
#[test]
fn yelp_repeated_build_is_stable() {
    let root = repo_root();
    let cases: &[(&str, &str)] = &[
        (
            "third_party/corpus/yelp/xslt/docbook/html/db2html.xsl",
            "harness/corpus/docs/book.xml",
        ),
        (
            "third_party/corpus/yelp/xslt/mallard/html/mal2html.xsl",
            "harness/corpus/docs/mallard.xml",
        ),
    ];
    for &(xsl, doc) in cases {
        if !root.join(xsl).exists() || !root.join(doc).exists() {
            eprintln!("skip: corpus absent ({})", xsl);
            continue;
        }
        let rounds = run_rounds(&root, xsl, doc, ROUNDS);
        for (i, out) in rounds.iter().enumerate().skip(1) {
            assert_eq!(rounds[0], *out, "yelp output drifted on round {i} of {xsl}");
        }
    }
}

/// The DocBook repeated-build road keeps its memory FLAT: the live libxml2 blocks
/// do not grow as the road runs again and again. This is the
/// hours-without-growth question in brief; the long run
/// drives the same road with the same counter.
#[test]
fn docbook_repeated_build_memory_is_flat() {
    let root = repo_root();
    let xsl = "third_party/corpus/docbook/html/docbook.xsl";
    let doc = "harness/corpus/docs/book.xml";
    if !root.join(xsl).exists() || !root.join(doc).exists() {
        eprintln!("skip: corpus absent ({})", xsl);
        return;
    }
    let counters = run_rounds_with_memory(&root, xsl, doc, ROUNDS);
    let total = crate::memcount::total();
    eprintln!(
        "DocBook memory road: live libxml2 blocks per round {:?}, {} allocations seen",
        counters, total
    );
    // The counter must be intercepting the road: a run that allocated nothing
    // through libxml2 would show 0 here, meaning the facility is not watching it.
    assert!(
        total > 0,
        "the counting allocator saw no libxml2 allocations"
    );
    // The live blocks must not grow across rounds: a road that keeps L blocks per
    // round grows the counter by L each round, while a balanced one stays flat.
    let first = counters[0];
    let last = *counters.last().unwrap();
    assert!(
        last <= first + MEMORY_GROWTH_TOLERANCE,
        "DocBook memory grew from {first} to {last} live libxml2 blocks"
    );
}
