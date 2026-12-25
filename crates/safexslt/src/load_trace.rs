//! xsltproc's `--load-trace` bit — the loader's
//! `Loaded URL=... ID=...` rows.
//!
//! xsltproc.c:552-553 installs ONE process-wide external-entity loader
//! (`xsltprocExternalEntityLoader`, :127-198) and libxml2 routes EVERY load
//! through it — the positionals, `xsl:import`/`xsl:include`, `document()`,
//! XInclude, an external DTD subset and an entity. xsltproc.c:672-674 counts
//! `-load-trace` / `--load-trace` inside the option loop, and the loader checks
//! the counter on EVERY load that SUCCEEDS (:155-161 on the default-loader
//! road, :177-183 on the `--path` retry road):
//!
//! ```text
//! Loaded URL="<url>" ID="<id or (null)>"
//! ```
//!
//! The URL is the loader's OWN argument — the name it was handed, BEFORE the catalog hook
//! downstream of it inside `xmlDefaultExternalEntityLoader` — so a catalog redirect does NOT change
//! the traced name (the hook replaces the resource the loader OPENS, not the URL it prints). The ID
//! is the road's: NULL on the positionals, imports, `document()` and XInclude, the declaration's
//! PUBLIC id on the external-subset and entity roads (probed shape 4: `ID="pub-id-xyz"`). A FAILED
//! load prints nothing here — the loader's warning row (:189-197) is the failure's only output.
//!
//! Thread-local for the reason (see [`crate::nonet`]): the C's counter is
//! a PROCESS-wide global, and the deep-stack worker starts with an empty
//! thread-local, so [`crate::run_on_deep_stack`] captures the value here and
//! installs it in the worker. One process per run, one thread per test — the
//! C's global and ours are visible to exactly the same code. The CLI's
//! positional reads run on the CALLING thread, where the bit is installed
//! directly, exactly like [`crate::verbose`].

use std::cell::Cell;

thread_local! {
    /// The `--load-trace` bit, false unless the CLI saw `-load-trace` or
    /// `--load-trace`. The C's counter (:674 `load_trace++`) only ever grows,
    /// so repeating the flag changes nothing.
    static LOAD_TRACE: Cell<bool> = const { Cell::new(false) };
}

/// Install the bit — the CLI collects the flag in the option loop (the C counts
/// it at :674, before the first read) and installs the collected value once,
/// before the first read, exactly like [`crate::verbose::set_verbose`].
pub fn set_load_trace(on: bool) {
    LOAD_TRACE.with(|slot| slot.set(on));
}

/// The bit in force — [`crate::run_on_deep_stack`] captures it here to hand to
/// its worker thread, and every load site reads it per row.
pub fn load_trace() -> bool {
    LOAD_TRACE.with(|slot| slot.get())
}

/// The row the loader prints for a successful load (xsltproc.c:156-160/178-182
/// — `fprintf(stderr, "Loaded URL=\"%s\" ID=\"%s\"\n", ...)`) — pure text, so
/// the tests pin the shape without touching stderr. An id that is merely EMPTY
/// is NOT null: the C prints `ID ? ID : "(null)"`, and only a NULL id becomes
/// `(null)`.
pub(crate) fn trace_line(url: &str, id: Option<&str>) -> String {
    format!("Loaded URL=\"{}\" ID=\"{}\"", url, id.unwrap_or("(null)"))
}

/// Print the row when the bit is on — the loader's :155-161 / :177-183 sites.
/// `url` is the name the loader was handed (or the `--path` candidate), `id`
/// the road's id (NULL on every road but the subset/entity ones).
pub fn emit(url: &str, id: Option<&str>) {
    if !load_trace() {
        return;
    }
    crate::stderr::line(format_args!("{}", trace_line(url, id)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bit_is_off_until_the_cli_installs_it() {
        // The test harness gives every test its own thread, so a test starts
        // with the C's shape: no `--load-trace` on the command line.
        assert!(!load_trace());
        set_load_trace(true);
        assert!(load_trace());
        // Nothing WIPES it (the C's counter only ever grows), but the tests
        // that turn it on restore the shape they found.
        set_load_trace(false);
        assert!(!load_trace());
    }

    #[test]
    fn the_row_carries_the_url_and_the_id_or_null() {
        // xsltproc.c:156-160 — the shape, byte for byte.
        assert_eq!(
            trace_line("a.xml", None),
            "Loaded URL=\"a.xml\" ID=\"(null)\""
        );
        assert_eq!(
            trace_line("a.xml", Some("pub-id-xyz")),
            "Loaded URL=\"a.xml\" ID=\"pub-id-xyz\""
        );
        // An EMPTY id is NOT null (:159-160 tests `ID`, not `*ID`).
        assert_eq!(
            trace_line("a.xml", Some("")),
            "Loaded URL=\"a.xml\" ID=\"\""
        );
    }
}
