#![no_main]
//! A transform through the C library: compile, apply, save, free.
mod capi;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let (style, doc, _) = capi::parts(data);
    capi::run(style, doc, None);
});
