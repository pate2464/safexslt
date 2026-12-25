//! xsltproc's `--timing`: how long each step of a run took, on the error stream.
//!
//! xsltproc.c calls the reader, XInclude and the transformation itself and measures around them (`startTimer` and
//! `endTimer`, xsltproc.c:236-262). Here one call of the engine does all three for an input, so the clock is stopped
//! inside, and there is one for the whole process: a transformation runs on a thread of its own.

use std::sync::Mutex;
use std::time::Instant;

use crate::locks::LockAnyway;

struct Clock {
    begin: Instant,
    /// The document that the engine reads next, as the command line names it.
    name: Option<String>,
    /// The document was the stylesheet too, and its reading was reported as that.
    was_read: bool,
}

static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);

/// Report the steps from now on.
pub fn switch_on() {
    *CLOCK.lock_anyway() = Some(Clock {
        begin: Instant::now(),
        name: None,
        was_read: false,
    });
}

/// A step begins.
pub fn start() {
    if let Some(clock) = CLOCK.lock_anyway().as_mut() {
        clock.begin = Instant::now();
    }
}

/// The step is over.
pub fn end(step: std::fmt::Arguments) {
    if let Some(clock) = CLOCK.lock_anyway().as_ref() {
        let took = clock.begin.elapsed().as_millis();
        crate::stderr::line(format_args!("{step} took {took} ms"));
    }
}

/// The document that the engine reads next. Without a name its steps are not reported.
pub fn expect(name: Option<&str>, was_read: bool) {
    if let Some(clock) = CLOCK.lock_anyway().as_mut() {
        clock.name = name.map(str::to_string);
        clock.was_read = was_read;
    }
}

/// The stylesheet was read.
pub(crate) fn stylesheet_read() {
    if let Some((name, _)) = expected() {
        end(format_args!("Parsing stylesheet {name}"));
    }
}

/// An input was read.
pub(crate) fn input_read() {
    if let Some((name, false)) = expected() {
        end(format_args!("Parsing document {name}"));
    }
}

/// Run the XInclude pass over the document that was just read.
pub(crate) fn xinclude<T>(pass: impl FnOnce() -> T) -> T {
    let name = expected();
    if name.is_some() {
        start();
    }
    let result = pass();
    if let Some((name, _)) = name {
        end(format_args!("XInclude processing {name}"));
    }
    result
}

/// The input is ready and the transformation begins.
pub(crate) fn transformation_begins() {
    if expected().is_some() {
        start();
    }
}

fn expected() -> Option<(String, bool)> {
    let clock = CLOCK.lock_anyway();
    let clock = clock.as_ref()?;
    Some((clock.name.clone()?, clock.was_read))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_of_a_document_are_reported_under_its_name() {
        assert!(expected().is_none());
        expect(Some("a.xml"), false);
        assert!(expected().is_none(), "nothing without --timing");
        switch_on();
        assert!(expected().is_none());
        expect(Some("a.xml"), false);
        assert_eq!(expected(), Some(("a.xml".to_string(), false)));
        assert_eq!(xinclude(|| 5), 5);
        expect(None, true);
        assert!(expected().is_none());
        *CLOCK.lock_anyway() = None;
    }
}
