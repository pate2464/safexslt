#![no_main]
//! A transform through the C library with all of libexslt registered.
mod capi;
use libfuzzer_sys::fuzz_target;

unsafe extern "C" {
    fn exsltRegisterAll();
}
// The function above comes from this crate.
use exslt as _;

fuzz_target!(|data: &[u8]| {
    // SAFETY: registering again changes nothing.
    unsafe { exsltRegisterAll() };
    let (style, doc, _) = capi::parts(data);
    capi::run(style, doc, None);
});
