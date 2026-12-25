#![no_main]
//! The XML parser: any bytes must give a document or an error, never a panic.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    safexslt::run_on_deep_stack(|| {
        safexslt::nonet::set_nonet(true);
        let _ = safexslt::parse::parser::parse(data);
    });
});
