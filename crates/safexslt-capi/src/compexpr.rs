//! The text of an expression that the host's libxml2 has compiled.
//!
//! libxml2 keeps the text (`comp->expr`, xpath.c:14247), but not for a plain path like `/r/x` or `.//a|b`: that
//! becomes a pattern to stream (xpath.c:14199-14201), and its text is gone. It is written again from the steps.

use core::ffi::{c_char, c_int, c_void};
use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::apply::c_to_string;
use crate::libxml2::{XmlChar, XmlXPathCompExpr};

/// An expression, and the prefixes in it when they are not the caller's.
pub(crate) struct Source {
    pub(crate) text: String,
    pub(crate) prefixes: Option<BTreeMap<String, String>>,
}

/// `_xmlXPathCompExpr` with the field that follows when patterns are built in (xpath.c:989-991). Only an expression
/// without a text is read this way, and only that field can be the reason that it has none.
#[repr(C)]
struct Streamed {
    comp: XmlXPathCompExpr,
    stream: *mut Pattern,
}

/// `_xmlPattern` (pattern.c:164-174).
#[repr(C)]
struct Pattern {
    data: *mut c_void,
    dict: *mut c_void,
    next: *mut Pattern,
    pattern: *const XmlChar,
    flags: c_int,
    nb_step: c_int,
    max_step: c_int,
    steps: *mut c_void,
    stream: *mut Stream,
}

/// `_xmlStreamComp` (pattern.c:100-106).
#[repr(C)]
struct Stream {
    dict: *mut c_void,
    nb_step: c_int,
    max_step: c_int,
    steps: *mut Step,
    flags: c_int,
}

/// `_xmlStreamStep` (pattern.c:91-96).
#[repr(C)]
struct Step {
    flags: c_int,
    name: *const XmlChar,
    ns: *const XmlChar,
    node_type: c_int,
}

/// `XML_STREAM_STEP_DESC` (pattern.c:48): `//` stands before the step.
const DESCENDANT: c_int = 1;
/// `XML_STREAM_FROM_ROOT` (pattern.c:62).
const FROM_ROOT: c_int = 1 << 15;
/// `XML_STREAM_ANY_NODE` (pattern.c:69): the step `.` at the end of `//.`.
const ANY_NODE: c_int = 100;

/// The text of `comp`. None for NULL and for an expression with neither a text nor a pattern.
///
/// # Safety
///
/// `comp` is NULL or a live expression that libxml2 has compiled.
pub(crate) unsafe fn source(comp: *mut XmlXPathCompExpr) -> Option<Source> {
    if comp.is_null() {
        return None;
    }
    // SAFETY: the contract above.
    unsafe {
        let expr = (*comp).expr;
        if !expr.is_null() {
            return Some(Source {
                text: c_to_string(expr.cast::<c_char>()),
                prefixes: None,
            });
        }
        // A pattern has no steps of its own in the expression (xpath.c:14250-14254).
        if (*comp).nbStep != 0 {
            return None;
        }
        pattern((*comp.cast::<Streamed>()).stream)
    }
}

/// The text of the alternatives of a pattern.
///
/// # Safety
///
/// `first` is NULL or live.
unsafe fn pattern(first: *mut Pattern) -> Option<Source> {
    let mut text = String::new();
    let mut prefixes = BTreeMap::new();
    let mut next = first;
    while !next.is_null() {
        // SAFETY: the contract above; a stream has `nb_step` steps, and names that end with a NUL.
        unsafe {
            let stream = (*next).stream;
            if stream.is_null() {
                return None;
            }
            if !text.is_empty() {
                text.push('|');
            }
            let count = usize::try_from((*stream).nb_step).unwrap_or(0);
            // The pattern of `.` has no steps (pattern.c:1343-1358).
            if count == 0 {
                text.push('.');
            }
            for i in 0..count {
                let step = &*(*stream).steps.add(i);
                let from_root = (*stream).flags & FROM_ROOT != 0;
                text.push_str(match (i, step.flags & DESCENDANT != 0) {
                    (0, true) if !from_root => ".//",
                    (_, true) => "//",
                    (0, false) if !from_root => "",
                    (_, false) => "/",
                });
                write_step(step, &mut text, &mut prefixes);
            }
            next = (*next).next;
        }
    }
    (!text.is_empty()).then_some(Source {
        text,
        prefixes: Some(prefixes),
    })
}

/// Write the test of a step. Its namespace gets a prefix of our own.
///
/// # Safety
///
/// The strings of `step` are NULL or end with a NUL.
unsafe fn write_step(step: &Step, text: &mut String, prefixes: &mut BTreeMap<String, String>) {
    if step.node_type == ANY_NODE {
        text.push('.');
        return;
    }
    // SAFETY: the contract above.
    let string = |s: *const XmlChar| (!s.is_null()).then(|| unsafe { c_to_string(s.cast()) });
    if let Some(uri) = string(step.ns) {
        let known = prefixes.iter().find(|(_, of)| **of == uri);
        let prefix = match known {
            Some((prefix, _)) => prefix.clone(),
            None => format!("n{}", prefixes.len()),
        };
        // Writing to a string cannot fail.
        let _ = write!(text, "{prefix}:");
        prefixes.insert(prefix, uri);
    }
    text.push_str(string(step.name).as_deref().unwrap_or("*"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(flags: c_int, name: &'static [u8], ns: &'static [u8], node_type: c_int) -> Step {
        let string = |s: &'static [u8]| {
            if s.is_empty() {
                core::ptr::null()
            } else {
                s.as_ptr()
            }
        };
        Step {
            flags,
            name: string(name),
            ns: string(ns),
            node_type,
        }
    }

    fn stream(steps: &mut [Step], flags: c_int) -> Stream {
        Stream {
            dict: core::ptr::null_mut(),
            nb_step: steps.len() as c_int,
            max_step: steps.len() as c_int,
            steps: steps.as_mut_ptr(),
            flags,
        }
    }

    fn alternative(stream: &mut Stream, next: *mut Pattern) -> Pattern {
        Pattern {
            data: core::ptr::null_mut(),
            dict: core::ptr::null_mut(),
            next,
            pattern: core::ptr::null(),
            flags: 0,
            nb_step: 0,
            max_step: 0,
            steps: core::ptr::null_mut(),
            stream,
        }
    }

    #[test]
    fn a_pattern_is_written_again() {
        let mut first = [step(0, b"r\0", b"", 1), step(1, b"x\0", b"urn:u\0", 1)];
        let mut second = [
            step(1, b"", b"urn:u\0", 1),
            step(0, b"", b"", 1),
            step(1, b"", b"", ANY_NODE),
        ];
        let mut third = [step(0, b"a\0", b"urn:v\0", 1)];
        let mut streams = [
            stream(&mut first, FROM_ROOT),
            stream(&mut second, 0),
            stream(&mut third, 0),
            stream(&mut [], 1 << 14),
        ];
        let [a, b, c, d] = &mut streams;
        let mut d = alternative(d, core::ptr::null_mut());
        let mut c = alternative(c, &mut d);
        let mut b = alternative(b, &mut c);
        let mut a = alternative(a, &mut b);
        // SAFETY: everything lives until the end of the test.
        let source = unsafe { pattern(&mut a) }.unwrap();
        assert_eq!(source.text, "/r//n0:x|.//n0:*/*//.|n1:a|.");
        let prefixes = source.prefixes.unwrap();
        assert_eq!(prefixes["n0"], "urn:u");
        assert_eq!(prefixes["n1"], "urn:v");
        // SAFETY: NULL is allowed.
        assert!(unsafe { pattern(core::ptr::null_mut()) }.is_none());
        assert!(unsafe { super::source(core::ptr::null_mut()) }.is_none());
    }
}
