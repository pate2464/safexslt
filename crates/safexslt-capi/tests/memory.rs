//! Compile, apply and free real-looking stylesheets again and again: nothing may stay behind.
//!
//! A program of its own, because it counts every block of the whole process: the engine's
//! (which includes the tables this library keeps beside the C structs) and libxml2's.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::{CString, c_void};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::time::Duration;

use safexslt::parse::{XSLT_PARSE_OPTIONS, parse_at};
use xslt::apply::apply_stylesheets;
use xslt::copyout::copy_out;
use xslt::libxml2::{
    XmlFreeFn, XmlMallocFn, XmlReallocFn, xmlFree, xmlFreeDoc, xmlMalloc, xmlMemSetup,
    xmlMemStrdup, xmlRealloc,
};
use xslt::save::save_result_to_string;
use xslt::stylesheet::{free_stylesheet, parse_stylesheet_file};

/// Live blocks and bytes of the engine, live blocks of libxml2.
static BLOCKS: AtomicIsize = AtomicIsize::new(0);
static BYTES: AtomicIsize = AtomicIsize::new(0);
static XML_BLOCKS: AtomicIsize = AtomicIsize::new(0);
/// All the blocks libxml2 ever asked for.
static XML_TOTAL: AtomicIsize = AtomicIsize::new(0);

struct Counting;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

// SAFETY: every call goes to the system allocator unchanged; only numbers are kept.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        BLOCKS.fetch_add(1, Relaxed);
        BYTES.fetch_add(layout.size() as isize, Relaxed);
        // SAFETY: the caller's contract is the system allocator's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        BLOCKS.fetch_sub(1, Relaxed);
        BYTES.fetch_sub(layout.size() as isize, Relaxed);
        // SAFETY: as above.
        unsafe { System.dealloc(block, layout) }
    }
}

/// The functions libxml2 used before.
static BEFORE: OnceLock<(XmlFreeFn, XmlMallocFn, XmlReallocFn)> = OnceLock::new();

fn before() -> &'static (XmlFreeFn, XmlMallocFn, XmlReallocFn) {
    BEFORE.get().expect("count_libxml2 ran first")
}

unsafe extern "C" fn xml_free(block: *mut c_void) {
    if !block.is_null() {
        XML_BLOCKS.fetch_sub(1, Relaxed);
    }
    // SAFETY: the block came from the same set of functions.
    unsafe { (before().0)(block) }
}

unsafe extern "C" fn xml_malloc(size: usize) -> *mut c_void {
    XML_BLOCKS.fetch_add(1, Relaxed);
    XML_TOTAL.fetch_add(1, Relaxed);
    // SAFETY: libxml2's own function.
    unsafe { (before().1)(size) }
}

unsafe extern "C" fn xml_realloc(block: *mut c_void, size: usize) -> *mut c_void {
    if block.is_null() {
        XML_BLOCKS.fetch_add(1, Relaxed);
    }
    // SAFETY: the block came from the same set of functions.
    unsafe { (before().2)(block, size) }
}

/// Count libxml2's blocks from here on. The blocks are the same, so older ones can still be freed.
fn count_libxml2() {
    // SAFETY: the four variables hold libxml2's functions, and nothing else runs yet.
    unsafe {
        BEFORE.get_or_init(|| (xmlFree, xmlMalloc, xmlRealloc));
        // Its own `strdup` calls the new malloc (globals.c:131), so it stays.
        xmlMemSetup(xml_free, xml_malloc, xml_realloc, xmlMemStrdup);
    }
}

/// One request of a server: compile the stylesheet, transform the document, free everything.
fn one_round(case: &Path) -> Vec<u8> {
    let path = |file| case.join(file).to_string_lossy().replace('\\', "/");
    let style_path = CString::new(path("style.xsl")).unwrap();
    let source = std::fs::read(path("input.xml")).unwrap();
    let source = parse_at(&source, Some(&path("input.xml")), XSLT_PARSE_OPTIONS).unwrap();
    // SAFETY: every pointer is live where it is used and is freed once.
    unsafe {
        let style = parse_stylesheet_file(style_path.as_ptr().cast());
        assert!(!style.is_null(), "{} did not compile", case.display());
        let doc = copy_out(&source, None).unwrap().doc();
        let result = apply_stylesheets(style, doc, std::ptr::null());
        assert!(!result.is_null(), "{} failed", case.display());
        let (mut text, mut len) = (std::ptr::null_mut(), 0);
        assert_eq!(save_result_to_string(&mut text, &mut len, result, style), 0);
        assert!(!text.is_null() && len > 0, "{} is empty", case.display());
        let bytes = std::slice::from_raw_parts(text.cast_const(), len as usize).to_vec();
        xmlFree(text.cast());
        xmlFreeDoc(result);
        xmlFreeDoc(doc);
        free_stylesheet(style);
        bytes
    }
}

fn live() -> [isize; 3] {
    [&BLOCKS, &BYTES, &XML_BLOCKS].map(|n| n.load(Relaxed))
}

/// The numbers once the thread of the last run is done with it. A run has its answer a moment before that, and an idle
/// thread ends after a while (not on Windows), so a number taken at once depends on how busy the computer is.
fn live_when_idle() -> [isize; 3] {
    std::thread::sleep(Duration::from_millis(300));
    live()
}

#[test]
fn two_hundred_rounds_leave_nothing_behind() {
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/cases");
    let mut cases: Vec<PathBuf> = std::fs::read_dir(cases)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("soak-")
        })
        .collect();
    cases.sort();
    assert!(cases.len() >= 10, "the stylesheets are missing");
    count_libxml2();
    xslt::extreg::register_all_exslt();
    let mut grown = Vec::new();
    for case in &cases {
        let expected = one_round(case);
        let mut after_20 = [0; 3];
        for round in 2..=200 {
            assert!(
                one_round(case) == expected,
                "round {round} of {}",
                case.display()
            );
            if round == 20 {
                after_20 = live_when_idle();
            }
        }
        let mut after_200 = live_when_idle();
        // What is only late goes away, a leak stays.
        for _ in 0..20 {
            if after_200 == after_20 {
                break;
            }
            after_200 = live_when_idle();
        }
        if after_200 != after_20 {
            grown.push(format!("{}: {after_20:?} -> {after_200:?}", case.display()));
        }
    }
    assert!(
        XML_TOTAL.load(Relaxed) > 0,
        "libxml2's blocks were not counted"
    );
    assert!(
        grown.is_empty(),
        "[blocks, bytes, libxml2's blocks] after rounds 20 and 200:\n{}",
        grown.join("\n")
    );
}
