// The macOS `.dylib` naming and version arguments, matching the real library.
//
// The build script runs `dylib_link_args` and passes the answers to the linker, so
// the library it produces carries the same file name, install name and version
// numbers as the real libexslt's macOS dylib. The function is pure (no environment,
// no I/O) so the unit tests below pin the choice for every system; the build script
// includes this file, so the arguments it emits and the arguments the tests pin can
// never drift apart. Regular comments (not an inner-doc header) because the build
// script includes this file after its own items.
//
// This mirrors `safexslt-capi`'s copy: the two C ABI crates are independent, so each
// carries its own chooser. The logic is the same libtool `darwin` rule; only the
// library's name and version-info differ (libexslt is `8:25:8`, configure.ac's
// LIBEXSLT_VERSION_INFO).

/// The linker arguments the macOS build gives the C library's `.dylib`.
///
/// `base` is the library's name without the `lib` prefix and the extension (`exslt`).
/// `current`, `revision` and `age` are the real library's libtool `-version-info`
/// triplet (libexslt's `configure.ac`, `LIBEXSLT_VERSION_INFO`: `8:25:8`).
///
/// Windows and Linux get nothing here. Windows has no install name or version
/// numbers to stamp; Linux's symbol surface is unversioned upstream and the build
/// script passes nothing for it. Only Apple targets take this road, so the Windows
/// and Linux outputs stay exactly as they were.
///
/// On macOS the real library's file name is `lib<base>.<major>.dylib` where the major
/// is `current - age`, and the install name is that soname under `@rpath` (relocatable:
/// a host adds its own run-path search entry). The version numbers macOS's linker
/// stamps are `current + 1` and `(current + 1).revision` — the `+1` because the linker
/// rejects a zero (libtool's `darwin` case, ltmain.sh).
pub fn dylib_link_args(
    target_os: &str,
    base: &str,
    current: u32,
    revision: u32,
    age: u32,
) -> Vec<String> {
    if target_os != "macos" {
        return Vec::new();
    }
    let major = current - age;
    let compat = current + 1;
    let soname = format!("lib{base}.{major}.dylib");
    vec![
        format!("-Wl,-install_name,@rpath/{soname}"),
        format!("-Wl,-compatibility_version,{compat}"),
        format!("-Wl,-current_version,{compat}.{revision}"),
    ]
}

#[cfg(test)]
mod tests {
    use super::dylib_link_args;

    #[test]
    fn windows_gets_no_arguments() {
        assert!(dylib_link_args("windows", "exslt", 8, 25, 8).is_empty());
    }

    #[test]
    fn linux_gets_no_arguments() {
        assert!(dylib_link_args("linux", "exslt", 8, 25, 8).is_empty());
    }

    #[test]
    fn macos_libexslt_names_and_versions_like_the_real_one() {
        // libexslt's version-info is 8:25:8 → major 0, compat 9.
        assert_eq!(
            dylib_link_args("macos", "exslt", 8, 25, 8),
            vec![
                "-Wl,-install_name,@rpath/libexslt.0.dylib",
                "-Wl,-compatibility_version,9",
                "-Wl,-current_version,9.25",
            ]
        );
    }
}
