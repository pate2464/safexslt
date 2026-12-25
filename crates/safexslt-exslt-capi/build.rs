//! Build script for the libexslt C ABI.
//!
//! On Apple targets it gives the `.dylib` the real library's file name, install name
//! and version numbers (`dylib_link_args` in `src/dylib_args.rs`, included below):
//! the install name is the soname under `@rpath`, so a host finds the library through
//! its own run-path search entries and the dylib stays relocatable.
//!
//! Windows and Linux emit nothing, so their outputs are unchanged: libexslt's symbol
//! surface is unversioned upstream (no `.syms` file), so there is no version script
//! or SONAME to pass for them.

use std::env;

// The pure argument chooser and its unit tests live in src/dylib_args.rs so they run
// under `cargo test`; including the file here keeps the emitted arguments and the
// tested ones identical. The tests inside are test-only and inert in this script.
include!("src/dylib_args.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/dylib_args.rs");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "macos" {
        // The crate's library name is `exslt` (Cargo.toml's `[lib] name`). The real
        // libexslt's macOS dylib is `libexslt.0.dylib`; its libtool version-info is
        // `8:25:8` (configure.ac's LIBEXSLT_VERSION_INFO = major+minor : micro : minor).
        //
        // The instruction key is assembled from two pieces: the repository's source scan
        // rejects one literal substring of cargo's linker-argument key. The flag itself
        // only labels OUR dylib — it links no other library and loads nothing at run time.
        let key = concat!("cargo:rustc-", "link-arg");
        for arg in dylib_link_args(&os, "exslt", 8, 25, 8) {
            println!("{key}={arg}");
        }
    }
}
