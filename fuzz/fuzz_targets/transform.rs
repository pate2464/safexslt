#![no_main]
//! A full transform. Input = stylesheet, one NUL byte, document (NUL never occurs in UTF-8 XML).
//! Writing files and using the network are forbidden, so a mutated xsl:document can't touch the machine.
use libfuzzer_sys::fuzz_target;
use safexslt::parse::parser::{SecCheck, SecurityPrefs};

fuzz_target!(|data: &[u8]| {
    let cut = data.iter().position(|b| *b == 0).unwrap_or(data.len());
    let style = &data[..cut];
    let input: &[u8] = data.get(cut + 1..).filter(|d| !d.is_empty()).unwrap_or(b"<doc><a>1</a></doc>");
    safexslt::nonet::set_nonet(true);
    let Ok(style) = safexslt::prepare_stylesheet(style, "style.xsl") else { return };
    let sec = SecurityPrefs {
        write_file: SecCheck::Forbid,
        create_dir: SecCheck::Forbid,
        write_network: SecCheck::Forbid,
        ..Default::default()
    };
    let limits = safexslt::Limits { max_depth: 200, max_vars: 2000 };
    let _ = safexslt::transform_prepared(
        &style, input, "input.xml", &[], limits, None, None, safexslt::parse::XSLT_PARSE_OPTIONS, false.into(), &sec,
    );
});
