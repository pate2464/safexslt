#![no_main]
//! XPath: compile an expression and evaluate it, as a parameter from outside, on a small document.
use libfuzzer_sys::fuzz_target;
use safexslt::parse::XSLT_PARSE_OPTIONS;
use std::sync::OnceLock;

const DOC: &[u8] = b"<r xmlns:p='urn:p' id='1'><a n='1'>x</a><p:a n='2'>-3.5</p:a><b><a>y</a><!--c--><?pi d?></b></r>";
const STYLE: &[u8] = b"<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:p='urn:p'>\
<xsl:param name='p'/><xsl:template match='/'><o><xsl:copy-of select='$p'/></o></xsl:template></xsl:stylesheet>";

fuzz_target!(|expr: &str| {
    static PREPARED: OnceLock<safexslt::compile::Stylesheet> = OnceLock::new();
    let style = PREPARED.get_or_init(|| safexslt::prepare_stylesheet(STYLE, "style.xsl").expect("the fixed stylesheet compiles"));
    let params = [safexslt::Param::xpath("p", expr)];
    let limits = safexslt::Limits { max_depth: 200, max_vars: 2000 };
    let _ = safexslt::transform_prepared(
        style, DOC, "input.xml", &params, limits, None, None, XSLT_PARSE_OPTIONS, false.into(), &Default::default(),
    );
});
