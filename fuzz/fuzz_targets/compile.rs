#![no_main]
//! Stylesheet parsing and compiling, without running it.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    safexslt::nonet::set_nonet(true);
    if let Ok(style) = safexslt::prepare_stylesheet(data, "style.xsl") {
        let _ = safexslt::validate_engine(&style);
    }
});
