//! Test-only: what this library exports. libexslt has no symbol file, so the list comes
//! from the export table of the real 0.8.25 (the same on Windows and Linux).

const LIBEXSLT_0_8_25: &[&str] = &[
    "exsltCommonRegister",
    "exsltCryptoRegister",
    "exsltDateRegister",
    "exsltDateXpathCtxtRegister",
    "exsltDynRegister",
    "exsltFuncRegister",
    "exsltLibexsltVersion",
    "exsltLibraryVersion",
    "exsltLibxmlVersion",
    "exsltLibxsltVersion",
    "exsltMathRegister",
    "exsltMathXpathCtxtRegister",
    "exsltRegisterAll",
    "exsltSaxonRegister",
    "exsltSetsRegister",
    "exsltSetsXpathCtxtRegister",
    "exsltStrRegister",
    "exsltStrXpathCtxtRegister",
];

#[test]
fn the_exports_are_those_of_the_real_library() {
    let mut names = Vec::new();
    for source in [include_str!("lib.rs")] {
        for item in source.split("#[unsafe(no_mangle)]").skip(1) {
            let words = item
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .filter(|word| !word.is_empty());
            let name = words
                .skip_while(|word| !["fn", "static"].contains(word))
                .find(|word| !["fn", "static", "mut"].contains(word));
            names.push(name.expect("an item follows the attribute"));
        }
    }
    names.sort_unstable();
    assert_eq!(names, LIBEXSLT_0_8_25);
}
