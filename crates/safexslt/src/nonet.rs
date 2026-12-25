//! xsltproc's `--nonet` bit — libxml2's `XML_PARSE_NONET`.
//!
//! The C keeps it in the `options` global (xsltproc.c:84) and ORs it in inside
//! the option loop (:626-628, `-nonet` AND `--nonet` both reach it). The bit
//! travels to a parser context TWO ways, and both roads end at the loader:
//!
//! * `xmlReadFile` / `htmlReadFile` for the stylesheet and every INPUT
//!   (xsltproc.c:330, :818) — `xmlCreateURLParserCtxt` puts the options on the
//!   context (parser.c:14741-14744) and then loads the file through
//!   `xmlLoadExternalEntity` (parser.c:13694);
//! * `xsltSetCtxtParseOptions(ctxt, options)` (xsltproc.c:379, :448) →
//!   `ctxt->parserOptions` → `xsltLoadDocument` hands it to the `document()`
//!   loader (documents.c:323), which installs it on a fresh context
//!   (documents.c:84, `xmlCtxtUseOptions`).
//!
//! The bit is TESTED by `xmlDefaultExternalEntityLoader` (xmlIO.c:3936-3943):
//! when it is set, the loader swaps in `xmlNoNetExternalEntityLoader`
//! (:4038-4063), which refuses a CASE-INSENSITIVE `ftp://` or `http://` prefix
//! with `xmlIOErr(XML_IO_NETWORK_ATTEMPT, uri)` — the row
//! `I/O error : Attempt to load network entity <uri>` (IOerr[] entry 43,
//! xmlIO.c:166) — and returns NULL BEFORE any read. `crate::runtime`'s
//! `load_failure_lines` turns that into the two stderr rows.
//!
//! THE WIPE: `--novalid` and `--nodtdattr` REPLACE the whole `options` set (xsltproc.c:759-762, an
//! assignment, not `|=`), so the bit is DROPPED — `--nonet --novalid` prints no refusal row
//! (probed: both shapes answer the plain http row instead). `--huge` (:738) and `--nodict` (:764)
//! only OR, so they never wipe it. The CLI computes the FINAL value after the loop — exactly where
//! the C does — and installs it here.
//!
//! Thread-local for the reason (see [`crate::parse::search`]): the loader
//! is a process-wide hook in the C, and the deep-stack worker starts with an
//! empty thread-local, so [`crate::run_on_deep_stack`] captures the value here
//! and installs it in the worker. One process per run, one thread per test —
//! the C's global and ours are visible to exactly the same code.

use std::cell::Cell;

thread_local! {
    /// The `XML_PARSE_NONET` bit, false unless the CLI installed `--nonet`.
    static NONET: Cell<bool> = const { Cell::new(false) };
}

/// Install the bit — xsltproc.c:628 sets it inside the option loop and
/// :759-762 may REPLACE the whole set, so the CLI computes the final value and
/// installs it once, before the first document is read.
pub fn set_nonet(on: bool) {
    NONET.with(|slot| slot.set(on));
}

/// The bit in force — [`crate::run_on_deep_stack`] captures it here to hand to
/// its worker thread, and the tests read it back.
pub fn nonet() -> bool {
    NONET.with(|slot| slot.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bit_is_off_until_the_cli_installs_it() {
        // The test harness gives every test its own thread, so a test starts
        // with the C's shape: no `--nonet` on the command line.
        assert!(!nonet());
        set_nonet(true);
        assert!(nonet());
        // The wipe installs `false` over a `true` (xsltproc.c:759-762).
        set_nonet(false);
        assert!(!nonet());
    }
}
