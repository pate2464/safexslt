#![no_main]
//! A transform with a context of the host's making: parameters, security preferences, an extension function
//! (`last` in `urn:fuzz`) and an extension element (`mark`).
mod capi;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let (style, doc, params) = capi::parts(data);
    capi::run(style, doc, Some(params));
});
