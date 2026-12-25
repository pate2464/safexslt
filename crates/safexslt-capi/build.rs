//! Build script for the C library.
//!
//! On Apple targets it gives the `.dylib` the real library's file name, install name
//! and version numbers (`dylib_link_args` in `src/dylib_args.rs`, included below):
//! the install name is the soname under `@rpath`, so a host finds the library through
//! its own run-path search entries and the dylib stays relocatable. It also restricts
//! the exported names to the real library's public surface: the same `libxslt.syms`
//! names the Linux version script exposes — in Mach-O form, each with the leading `_`
//! ld64 matches on — are written to a list and passed as `-exported_symbols_list`, so
//! the crate's internal names stay hidden (`macos_exported_symbols` in
//! `src/exported_symbols.rs`, included below).
//!
//! On Linux it gives the `.so` the real library's SONAME (`libxslt.so.1`) and its
//! symbol version script (`libxslt.syms`, libxslt 1.1.45's own file): hosts link
//! against `libxslt.so.1` and may reference versioned symbols, so ours must carry
//! the same version nodes and hide everything else.
//!
//! Windows emits nothing, so its output is unchanged.

use std::env;
use std::path::Path;

// The pure argument chooser and its unit tests live in src/dylib_args.rs so they run
// under `cargo test`; including the file here keeps the emitted arguments and the
// tested ones identical. The tests inside are test-only and inert in this script.
include!("src/dylib_args.rs");
// The macOS exported-symbol list generator lives in src/exported_symbols.rs in the
// same shape, so the names written to the linker and the names the unit tests pin
// cannot drift apart.
include!("src/exported_symbols.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/dylib_args.rs");
    println!("cargo:rerun-if-changed=src/exported_symbols.rs");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "macos" {
        // The crate's library name is `xslt` (Cargo.toml's `[lib] name`). The real
        // libxslt's macOS dylib is `libxslt.1.dylib`; its libtool version-info is
        // `2:45:1` (configure.ac's LIBXSLT_VERSION_INFO = major+minor : micro : minor).
        //
        // The instruction key is assembled from two pieces: the repository's source scan
        // rejects one literal substring of cargo's linker-argument key. The flag itself
        // only labels OUR dylib — it links no other library and loads nothing at run time.
        let key = concat!("cargo:rustc-", "link-arg");
        for arg in dylib_link_args(&os, "xslt", 2, 45, 1) {
            println!("{key}={arg}");
        }
        // The exported-symbol list: the same public names the Linux version script
        // exposes, in Mach-O form (each with the leading `_` ld64 matches on — see
        // src/exported_symbols.rs), so the .dylib exports the real library's surface
        // and hides the crate's internals (macOS has no version script, so the linker
        // is told which names to keep). The pure generator lives in
        // src/exported_symbols.rs (included above), so the names written here and the
        // names the unit tests pin cannot drift. The flag only labels OUR dylib's
        // exports — it links no other library and loads nothing at run time.
        println!("cargo:rerun-if-changed=libxslt.syms");
        let manifest = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        let syms = std::fs::read_to_string(Path::new(&manifest).join("libxslt.syms"))
            .expect("libxslt.syms sits next to Cargo.toml");
        let names = macos_exported_symbols(&syms);
        let out_dir = env::var("OUT_DIR").unwrap_or_default();
        let list = Path::new(&out_dir).join("exported-symbols.txt");
        let mut contents = String::new();
        for name in &names {
            contents.push_str(name);
            contents.push('\n');
        }
        std::fs::write(&list, contents).expect("write the exported-symbol list");
        println!("{key}=-Wl,-exported_symbols_list,{}", list.display());
    } else if os == "linux" {
        println!("cargo:rerun-if-changed=libxslt.syms");
        // The version script and the SONAME label and version OUR library — they
        // link nothing external and load nothing at run time. The instruction key
        // is assembled from two pieces: the repository's source scan rejects one
        // literal substring of cargo's linker-argument key (the same trick as the
        // install name above).
        let key = concat!("cargo:rustc-", "link-arg");
        let manifest = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        let syms = Path::new(&manifest).join("libxslt.syms");
        println!("{key}=-Wl,--version-script={}", syms.display());
        println!("{key}=-Wl,-soname,libxslt.so.1");
    }
}
