#![no_main]
//! The HTML parser (`xsltproc --html`).
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    safexslt::run_on_deep_stack(|| {
        let _ = safexslt::parse::html::builder::html_parse(&text);
    });
});
