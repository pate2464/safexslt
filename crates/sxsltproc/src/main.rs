//! `sxsltproc` — xsltproc-compatible CLI.
//!
//! See ARCHITECTURE.md in the repository root for how it uses the engine.
//!
//! Usage (subset of xsltproc; the differential harness relies on this exact interface):
//!   sxsltproc [--param NAME XPATH]... [--stringparam NAME VALUE]... [--maxdepth N] [--maxvars N] [-o FILE] STYLESHEET INPUT [INPUT ...]
//!
//! EVERY option of xsltproc.c's loop (:555-756) is recognised — an
//! UNKNOWN one prints "Unknown option %s" (stderr) + the long usage (STDOUT)
//! and exits 3; the first bare "-" ends option validation; a run with NO
//! positional exits 0 quietly. `--html` routes EVERY input
//! positional through the HTML reader (xsltproc.c:314-334 `htmlReadFile`/
//! `htmlReadFd`; the stylesheet stays XML at :818). `--encoding` forces
//! the INPUT's decoding. `--novalid` / `--nodtdattr` REPLACE the
//! parse-option set (:759-762) and reach the stylesheet and every input read.
//!
//! (xsltproc.c:815-884): there is ONE stylesheet — the first positional — and
//! EVERY positional after it is an input, each transformed in turn; a `-` document is
//! STDIN (`xsltReadFile` → `xmlReadFd(STDIN_FILENO, "-", ...)`, and libxml2's
//! `xmlReadFile("-")` has the same backward-compat rule, parser.c:13462-13464).
//!
//! Exit codes follow xsltproc: 0 ok, 1-11 errors (harness only checks zero / non-zero).

// `expect` stays possible: its text says why the value is always there.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

#[cfg(windows)]
#[global_allocator]
static ALLOCATOR: dlmalloc::GlobalDlmalloc = dlmalloc::GlobalDlmalloc;

mod files;
mod options;
mod transform;

use files::*;
use options::*;
use transform::*;

use safexslt::compile::Stylesheet;
use safexslt::parse::parser::{SecCheck, SecurityPrefs};
use safexslt::{Error, FrontStylesheet, Limits, Param, SavedOutput, prepare_stylesheet_front};
use std::io::{Read, Write};
use std::process::ExitCode;

/// [`Run::run`] for the tests: the stylesheet is where its name says.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn run_inputs(
    xsl: &[u8],
    style_name: &str,
    inputs: &[String],
    params: &[Param],
    limits: Limits,
    out_base: Option<&str>,
    out_path: Option<&[String]>,
    noout: bool,
    html: bool,
    encoding: Option<&str>,
    parse_opts: safexslt::parse::ParseOptions,
    xinclude: bool,
    xincludestyle: bool,
    sec: &SecurityPrefs,
) -> u8 {
    let run = Run {
        params,
        limits,
        output: out_base,
        output_files: out_path,
        noout,
        html,
        encoding,
        parse_opts,
        xinclude: xinclude.into(),
        xincludestyle,
        debug: false,
        repeat: 0,
        sec,
    };
    let stylesheet = Source {
        bytes: xsl,
        name: style_name,
        base: style_name,
    };
    run.run(stylesheet, inputs)
}

/// Keep room in this thread, the engine's.
///
/// In every thread but the first, glibc asks the system for memory page by page. After a block of this size was given
/// back, it takes blocks up to that size from the thread's pool and keeps twice as much in there (mallopt(3),
/// M_MMAP_THRESHOLD), so the second block stays with the pool.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn reserve_memory() {
    const ROOM: usize = 30 << 20;
    for size in [ROOM, ROOM - 4096] {
        drop(std::hint::black_box(Vec::<u8>::with_capacity(size)));
    }
}

fn main() -> ExitCode {
    ExitCode::from(safexslt::on_one_deep_stack(program))
}

/// The whole program. The answer is the exit code.
fn program() -> u8 {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    reserve_memory();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // xsltproc.c:533-535: ZERO arguments prints the LONG usage on STDOUT and returns 1 (probed:
    // stderr EMPTY). Before this the CLI printed one short usage line on stderr + rc 2 — both sides
    // failed, only the stream and the code differed.
    if args.is_empty() {
        let (usage, code) = zero_args_result();
        print!("{usage}");
        let _ = std::io::stdout().flush();
        return code;
    }
    // The C's two loops (xsltproc.c:555-756 and :775-866): EVERY option
    // is recognised (an UNKNOWN one exits 3 with the long usage on stdout), the
    // first bare "-" ends option validation, and a run with NO positional is a
    // quiet rc 0 — `cur` stays NULL and the input loop is skipped.
    let code = match scan(&args) {
        Scanned::Exit(code) => return code,
        Scanned::Empty => 0,
        Scanned::Run {
            style,
            inputs,
            opts,
        } => run(&style, &inputs, *opts),
    };
    // `xmlCleanupParser` at the end of every run (xsltproc.c:894).
    safexslt::parse::catalog::cleanup();
    code
}

/// Load the stylesheet, transform the inputs and answer the exit code.
fn run(style_name: &str, inputs: &[String], opts: Opts) -> u8 {
    // `--maxdepth` / `--maxvars`: xsltproc sets the GLOBALS
    // `xsltMaxDepth` / `xsltMaxVars`; the engine carries the pair as a `Limits`
    // instead (one process per run — the same value either way).
    // xsltproc.c:759-764: `--novalid` REPLACES the option set with
    // NOENT | NOCDATA, `--nodtdattr` (and no `--novalid`) with
    // NOENT | DTDLOAD | NOCDATA, and neither flag leaves
    // [`safexslt::parse::XSLT_PARSE_OPTIONS`]. The C computes this AFTER the
    // loop, so a `--nonet` / `--huge` bit set inside it (:628, :738) is WIPED by
    // the replacement. The `--nonet` half of that is now OBSERVABLE
    // (the loader's refusal row), so [`Opts::nonet_in_force`] carries the same
    // wipe for the bit below. `--huge` is OBSERVABLE too (the parser's
    // depth caps), so [`Opts::huge_in_force`] carries its wipe as well, and
    // `--nodict` survives the ASSIGN at :763-764.
    let parse_opts = opts.parse_opts();
    // The `XML_PARSE_NONET` bit after the wipe (:759-762 ASSIGN the
    // `--novalid` / `--nodtdattr` set, dropping the bit :628 set inside the
    // loop). Computed HERE, where the C computes it, and installed below before
    // the first read.
    let nonet = opts.nonet_in_force();
    let Opts {
        params,
        output,
        max_depth,
        max_vars,
        noout,
        html,
        encoding,
        novalid: _,
        nodtdattr: _,
        xinclude,
        xincludestyle,
        sec,
        paths,
        rng_seed,
        nonet: _,
        // Both bits travel inside `parse_opts` (:738 HUGE, :764
        // NODICT), so neither needs a separate local here.
        huge: _,
        nodict: _,
        verbose,
        load_trace,
        profile,
        debug,
        repeat,
        fixed,
        timing,
        dump_extensions: _,
    } = opts;
    if fixed {
        // The threads that do the work take it over from this one.
        safexslt::Mode::Fixed.stay();
    }
    if timing {
        safexslt::timing::switch_on();
    }
    // xsltproc.c:552-553 installs `xsltprocExternalEntityLoader` as the
    // process-wide external-entity loader BEFORE the option loop, and `parsePath`
    // (:647-650) fills the array the loader searches. Nothing is read during the
    // loop, so installing the collected list here is the same shape: EVERY load
    // from now on — the stylesheet, every input, import/include, document(),
    // XInclude, an external DTD subset — retries the failed ones under these
    // paths (`safexslt::parse::search`).
    safexslt::parse::search::set_search_paths(paths);
    // xsltproc.c:628 ORs `XML_PARSE_NONET` into the `options`
    // global and :759-762 may REPLACE that set, so the loader sees the bit only
    // when neither `--novalid` nor `--nodtdattr` was given. The C reads the bit
    // through the parse context on every load, and nothing is read during the
    // option loop, so installing the collected value here is the same shape:
    // every load from now on — the stylesheet, every input, `document()` —
    // answers the refusal row for a matched scheme (`safexslt::nonet`).
    safexslt::nonet::set_nonet(nonet);
    // xsltproc.c:566-569 installs `xsltSetGenericDebugFunc(stderr, NULL)` INSIDE the option loop,
    // before the first read, and nothing wipes it, so installing the collected bit here is the same
    // shape: every attribute-set debug line the engine reaches answers on stderr
    // (`safexslt::verbose`).
    safexslt::verbose::set_verbose(verbose);
    // xsltproc.c:672-674 counts `-load-trace` / `--load-trace` inside the option loop, BEFORE the
    // first read, and the loader checks the counter on every load that succeeds; nothing wipes it,
    // so installing the collected bit here is the same shape: every successful load from now on —
    // the positionals, imports, document(), XInclude, subsets, entities — answers its `Loaded
    // URL=... ID=...` row on stderr (`safexslt::load_trace`).
    safexslt::load_trace::set_load_trace(load_trace);
    // xsltproc.c:617-625 counts `--profile` / `-norman` inside the
    // option loop, BEFORE the first read, and the bit reaches the transform as the
    // `stderr` profile stream (:384-390/456-462 → transform.c:5879-5881
    // `ctxt->profile = 1`); nothing wipes it, so installing the collected bit here
    // is the same shape: the engine's template counters are LIVE behind it (`safexslt::profile`).
    safexslt::profile::set_profile(profile);
    // xsltproc.c:538 seeds the CRT's generator with `time(NULL)` and
    // :746 re-seeds it for a POSITIVE `--seed-rand`. The C calls `srand` inside
    // the option loop, and nothing reads the generator before the transform, so
    // installing the collected seed here is the same shape.
    if let Some(seed) = rng_seed {
        safexslt::rng::srand(seed as u32);
    }
    // xsltproc's diagnostics and exit codes. A stylesheet that
    // cannot be read → `cannot parse %s`, exit 4 (xsltproc.c:837-840 —
    // xmlReadFile returned NULL). It is read ONCE, before the input loop
    // (:818), and a failure there ends the run (:839 `cur = NULL` + :863 `break`,
    // so :870's loop never runs). An input that cannot be read is the loop's
    // own `unable to parse %s`, exit 6 (:875-879), which does NOT end it.
    // xsltproc adds no reason text of its own here — libxml2's generic handler
    // prints the parse errors during xmlReadFile itself (our engine does not
    // reproduce those lines yet).
    // The stylesheet is ALWAYS the XML road (:818 calls
    // `xmlReadFile` even under `--html`), so it never takes road (f).
    let (xsl, xsl_stamp) = match read_document(style_name, false) {
        Ok(pair) => pair,
        Err(_) => {
            // :818 reads the stylesheet through `xmlReadFile`, so a
            // LOAD failure leaves the loader's rows before `cannot parse %s`
            // (:837-839) — the same shape as the input road below.
            emit_positional_load_failure(style_name, true);
            return 4;
        }
    };
    // The transform pipeline parses every document — stylesheet, input,
    // document(), import/include, external DTDs — with XSLT_PARSE_OPTIONS
    // (libxslt/xslt.h:54) and rejects the run on a well-formedness error
    // (exit 6); the file paths are the base URIs external subsets and entities
    // resolve against. Each document is therefore parsed exactly once, inside
    // the pipeline .
    let mut limits = Limits::default();
    if let Some(v) = max_depth {
        limits.max_depth = v;
    }
    if let Some(v) = max_vars {
        limits.max_vars = v;
    }
    // xsltproc canonicalises the `-o` path BEFORE handing it to libxslt (xsltproc.c:570-579
    // `xmlCanonicPath`, Windows/Cygwin builds) and libxslt stores THAT string as `ctxt->outputFile`
    // (transform.c:5890-5893) — the base a document element's relative @href resolves against
    // (transform.c:3468). libxml2 2.11.9 has NO `xmlConvertUriToPath` — the save reaches
    // `xmlFileOpenW` directly (xmlIO-2.11.9.c:884-922), whose two prefixes keep NO leading slash on
    // Windows and which has no `file:/` arm at all. So `-o file:///o.txt` writes `o.txt` in the cwd
    // (probed: the judge rc 0), and `-o C:\out.xml` — canonicalised to `file:/C:/out.xml` — FAILS
    // on both sides (rc 11, `I/O error : Invalid argument`, no file).
    let out_base = output.as_deref().map(safexslt::canonic_output);
    // `-o -` prints the result to STDOUT and creates NO
    // file. xsltproc.c:443-461 routes a non-NULL `output` through
    // `xsltRunStylesheetUser` → `xsltSaveResultToFilename(output, ...)` →
    // `xmlOutputBufferCreateFilename`, and `xmlOutputDefaultOpen`
    // (xmlIO.c:1271-1272) special-cases exactly that name:
    // `if (!strcmp(filename, "-")) fd = dup(STDOUT_FILENO);`. The comparison
    // runs on the CANONICALISED argument, before `xmlConvertUriToPath`, so
    // `-o file:-` stays an ordinary filename. Without `-o` the C calls
    // `xsltSaveResultToFile(stdout, ...)` (xsltproc.c:419) — the same target.
    let out_path = file_target(out_base.as_deref());
    // Every remaining positional is an INPUT, transformed in
    // turn (xsltproc.c:870-884), and the stylesheet is compiled ONCE before the
    // loop (:818-861). With ZERO inputs the loop is empty: exit 0, NO output.
    // Each input writes to the SAME `-o` target (or to stdout) and the exit code
    // is `errorno` — the code of the LAST input that failed, never reset by a
    // later success.
    let run = Run {
        params: &params,
        limits,
        output: out_base.as_deref(),
        output_files: out_path.as_deref(),
        noout,
        html,
        encoding: encoding.as_deref(),
        parse_opts,
        xinclude: xinclude.into(),
        xincludestyle,
        debug,
        repeat,
        sec: &sec,
    };
    let stylesheet = Source {
        bytes: &xsl,
        name: style_name,
        base: &xsl_stamp,
    };
    run.run(stylesheet, inputs)
}

#[cfg(test)]
mod tests;
