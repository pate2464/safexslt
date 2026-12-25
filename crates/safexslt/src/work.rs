//! WORK counters — the deterministic half of the performance guard.
//!
//! Wall-clock numbers move with the machine and the load, so a change that makes
//! the engine do MORE work can hide behind a quiet measurement. These two
//! counters record the work that grows when a change is careless:
//!
//! * [`WorkCount::matches_tried`] — candidate template patterns tested against a
//!   node: every `xsltTestCompMatch` (pattern.c:936) the template lookup runs.
//!   Counted at the two sites that test an entry of a template list
//!   (`crate::lookup`: the named list and the priority / position conflict
//!   scan), so it is exactly the matcher's candidate work.
//! * [`WorkCount::nodes_visited`] — nodes the engine processes, one per
//!   `xsltProcessOneNode` (transform.c:2115): the walk's own work.
//!
//! The counters exist ONLY in a debug build. A release build compiles the three
//! `note_*` call sites and this module's state away, so the product pays nothing
//! for the guard; the unit tests below pin them in the test profile, where they
//! do count. The counts themselves are an algorithm property — the same run does
//! the same work in both profiles, only the recording differs.
//!
//! Thread-local like [`crate::nonet`], but NOT carried across
//! [`crate::run_on_deep_stack`]: a run through the worker thread counts on the
//! WORKER, so a reader must be on that thread. The unit tests call
//! [`crate::runtime::apply_stylesheet`] directly and read their own thread.

#[cfg(debug_assertions)]
use std::cell::Cell;

/// One thread's counted work — the two pieces the guard watches.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkCount {
    /// Candidate template patterns tested against a node.
    pub matches_tried: u64,
    /// Nodes the engine processed (`xsltProcessOneNode`).
    pub nodes_visited: u64,
}

#[cfg(debug_assertions)]
thread_local! {
    static COUNTS: Cell<WorkCount> =
        const { Cell::new(WorkCount { matches_tried: 0, nodes_visited: 0 }) };
}

/// Record one candidate template pattern tested against a node — the matcher's
/// share of the work. Its call sites are compiled out of a release build.
#[cfg(debug_assertions)]
pub fn note_match_tried() {
    bump(|w| w.matches_tried += 1);
}

/// Record one node the engine processed — the walk's share of the work. Its
/// call sites are compiled out of a release build.
#[cfg(debug_assertions)]
pub fn note_node_visited() {
    bump(|w| w.nodes_visited += 1);
}

/// Zero the counters on the calling thread — a test that counts one run resets
/// first, so a thread that already ran another transform does not pollute it.
#[cfg(debug_assertions)]
pub fn reset() {
    COUNTS.with(|c| c.set(WorkCount::default()));
}

/// A copy of the calling thread's counters.
#[cfg(debug_assertions)]
pub fn snapshot() -> WorkCount {
    COUNTS.with(|c| c.get())
}

#[cfg(debug_assertions)]
fn bump(f: impl Fn(&mut WorkCount)) {
    COUNTS.with(|c| {
        let mut w = c.get();
        f(&mut w);
        c.set(w);
    });
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::compile::Stylesheet;
    use crate::parse::parse;
    use crate::runtime::apply_stylesheet;

    const XSLT: &str = "http://www.w3.org/1999/XSL/Transform";

    /// The fixture's template count — "many templates", the shape the guard is
    /// for.
    const TEMPLATES: usize = 40;
    /// Today's work for [`work(TEMPLATES)`]: the walk visits the document node,
    /// its four children and the one grandchild, and the matcher tests the 40
    /// candidates against every node it reaches (the document node also runs the
    /// element list a second time, and so does the text node).
    const NODES_PIN: u64 = 6;
    const MATCHES_PIN: u64 = 281;

    fn sheet(body: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"{XSLT}\">\n{body}\n</xsl:stylesheet>\n"
        )
    }

    /// A sheet with `n` templates that match NOTHING in [`INPUT`]: every one
    /// is `*[@q{i}]`, an element step with no lookup name, so they ALL land in
    /// the generic element bucket (pattern.c:2147-2153) and every node the walk
    /// reaches tests the whole list before giving up — the shape that makes the
    /// candidate count sensitive to the template count. A plain `match="z0"`
    /// would NOT do it: a name pattern goes to the NAME lists
    /// (pattern.c:2102-2106), which a node of another name never scans. The
    /// predicate is what makes them fail; the input carries no attributes.
    fn many_templates(n: usize) -> String {
        let mut body = String::from(
            r#"<xsl:template match="/"><out><xsl:apply-templates/></out></xsl:template>"#,
        );
        for i in 0..n {
            body.push_str(&format!(r#"<xsl:template match="*[@q{i}]"/>"#));
        }
        sheet(&body)
    }

    const INPUT: &str = "<?xml version=\"1.0\"?>\n<doc><a><b/></a><c/>tail<d/></doc>\n";

    /// Run the `n`-template sheet over [`INPUT`] and return the work it did.
    fn work(n: usize) -> WorkCount {
        let xsl = many_templates(n);
        let style = Stylesheet::compile(parse(xsl.as_bytes()).unwrap()).unwrap();
        let mut doc = parse(INPUT.as_bytes()).unwrap();
        reset();
        apply_stylesheet(&style, &mut doc, &[]).unwrap();
        snapshot()
    }

    #[test]
    fn work_counts_are_pinned_for_a_many_template_sheet() {
        let w = work(TEMPLATES);
        // The pins are TODAY'S work for this fixture, and they are CEILINGS: a
        // change that does MORE fails here on purpose, because the rule is that
        // no change may add work without an explicit decision. A change that does LESS passes — nothing
        // has to be defended downward. A deliberate growth updates the pin in
        // the same change, with the reason in the commit message.
        assert!(
            w.nodes_visited <= NODES_PIN,
            "nodes visited grew: {} > {NODES_PIN}",
            w.nodes_visited
        );
        assert!(
            w.matches_tried <= MATCHES_PIN,
            "template matches tried grew: {} > {MATCHES_PIN}",
            w.matches_tried
        );
    }

    #[test]
    fn more_templates_mean_more_matches_tried() {
        // The guard is only worth keeping if it measures what it claims: the
        // candidate count must follow the template count, not the machine.
        let few = work(4);
        let many = work(TEMPLATES);
        assert!(
            many.matches_tried > few.matches_tried,
            "matches tried did not grow with the template count: {} vs {}",
            many.matches_tried,
            few.matches_tried
        );
    }
}
