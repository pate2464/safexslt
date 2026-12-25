//! Many threads share one compiled stylesheet, as libxslt allows, each with its own document
//! and transform context. Then the same while other threads change the library's global state.
//!
//! It calls the functions behind the exported ones, in the order a C program would.

use std::ffi::{CString, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

use safexslt::parse::{XSLT_PARSE_OPTIONS, parse_at};
use xslt::apply::apply_stylesheets;
use xslt::copyout::copy_out;
use xslt::errhook::set_generic_error_func;
use xslt::extreg::{lookup_function, register_all_exslt, register_function, unregister_function};
use xslt::libxml2::{xmlFree, xmlFreeDoc};
use xslt::libxslt::XsltStylesheet;
use xslt::save::save_result_to_string;
use xslt::stylesheet::{free_stylesheet, parse_stylesheet_file};

const THREADS: usize = 16;
const ROUNDS: usize = 200;

/// The library's state is one for the process, so the tests of this file take turns.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn case(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/cases")
        .join(name)
}

/// A compiled stylesheet that several threads may use.
struct Shared(*mut XsltStylesheet);

// SAFETY: libxslt allows transforms in many threads with one stylesheet; that is what is tested.
unsafe impl Send for Shared {}
// SAFETY: as above.
unsafe impl Sync for Shared {}

impl Shared {
    fn compile(name: &str) -> Shared {
        let path = case(name).join("style.xsl");
        let path = CString::new(path.to_string_lossy().replace('\\', "/")).unwrap();
        // SAFETY: the path is a C string.
        let style = unsafe { parse_stylesheet_file(path.as_ptr().cast()) };
        assert!(!style.is_null(), "{name} did not compile");
        Shared(style)
    }

    /// Transform a fresh copy of the case's document and save the result.
    fn apply(&self, name: &str) -> Vec<u8> {
        let path = case(name).join("input.xml");
        let source = std::fs::read(&path).unwrap();
        let url = path.to_string_lossy().replace('\\', "/");
        let source = parse_at(&source, Some(&url), XSLT_PARSE_OPTIONS).unwrap();
        // SAFETY: every pointer is live where it is used and is freed once, by this thread.
        unsafe {
            let doc = copy_out(&source, None).unwrap().doc();
            let result = apply_stylesheets(self.0, doc, std::ptr::null());
            assert!(!result.is_null(), "{name} failed");
            let (mut text, mut len) = (std::ptr::null_mut(), 0);
            assert_eq!(
                save_result_to_string(&mut text, &mut len, result, self.0),
                0
            );
            assert!(!text.is_null() && len > 0, "{name} is empty");
            let bytes = std::slice::from_raw_parts(text.cast_const(), len as usize).to_vec();
            xmlFree(text.cast());
            xmlFreeDoc(result);
            xmlFreeDoc(doc);
            bytes
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: the last owner frees it.
        unsafe { free_stylesheet(self.0) }
    }
}

/// All the threads transform with `style`; the number of answers that differ from `expected`.
fn wrong_answers(style: &Shared, name: &str, expected: &[u8]) -> usize {
    let wrong = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| {
                for _ in 0..ROUNDS {
                    if style.apply(name) != expected {
                        wrong.fetch_add(1, Relaxed);
                    }
                }
            });
        }
    });
    wrong.into_inner()
}

#[test]
fn threads_share_one_stylesheet() {
    let _turn = turn();
    // Some of the stylesheets call EXSLT functions.
    register_all_exslt();
    for name in ["soak-invoice", "soak-manual"] {
        let style = Shared::compile(name);
        let expected = style.apply(name);
        assert_eq!(wrong_answers(&style, name, &expected), 0, "{name}");
    }
}

unsafe extern "C" fn nothing(_ctxt: *mut c_void, _nargs: c_int) {}

#[test]
fn threads_share_one_stylesheet_while_others_change_the_global_state() {
    let _turn = turn();
    // Some of the stylesheets call EXSLT functions.
    register_all_exslt();
    let name = "soak-report";
    let style = Shared::compile(name);
    let expected = style.apply(name);
    let stop = AtomicBool::new(false);
    let work = [
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
    ];
    let wrong = std::thread::scope(|s| {
        for other in ["soak-rss", "soak-text"] {
            let (stop, work) = (&stop, &work);
            s.spawn(move || {
                let expected = Shared::compile(other).apply(other);
                while !stop.load(Relaxed) {
                    let fresh = Shared::compile(other);
                    assert!(fresh.apply(other) == expected, "{other}");
                    work[0].fetch_add(1, Relaxed);
                }
            });
        }
        s.spawn(|| {
            while !stop.load(Relaxed) {
                // SAFETY: NULL brings back the library's own handler.
                unsafe { set_generic_error_func(std::ptr::null_mut(), std::ptr::null_mut()) };
                work[1].fetch_add(1, Relaxed);
                std::thread::yield_now();
            }
        });
        for uri in [c"urn:one", c"urn:two"] {
            let (stop, work) = (&stop, &work);
            s.spawn(move || {
                let (name, uri) = (c"f".as_ptr().cast(), uri.as_ptr().cast());
                while !stop.load(Relaxed) {
                    // SAFETY: C strings, and a function that lives as long as the program.
                    unsafe {
                        assert_eq!(register_function(name, uri, nothing as *mut c_void), 0);
                        assert!(!lookup_function(name, uri).is_null());
                        assert_eq!(unregister_function(name, uri), 0);
                        assert!(lookup_function(name, uri).is_null());
                    }
                    work[2].fetch_add(1, Relaxed);
                    std::thread::yield_now();
                }
            });
        }
        let wrong = wrong_answers(&style, name, &expected);
        stop.store(true, Relaxed);
        wrong
    });
    assert_eq!(wrong, 0);
    for (what, count) in ["compile", "error handler", "register"].iter().zip(&work) {
        assert!(count.load(Relaxed) > 0, "{what}: nothing happened");
    }
}
