//! Unit tests of `serialize.rs` and its modules.

mod escape;
mod general;
mod html;
mod ibm280;
mod raw_bytes;
mod xhtml;

use super::*;
use crate::parse::parse;

fn s(doc: &Document, opts: &SaveOptions) -> String {
    String::from_utf8(serialize_document(doc, opts)).unwrap()
}

fn t(src: &[u8]) -> String {
    String::from_utf8(serialize_text(&parse(src).unwrap())).unwrap()
}

/// Build a one-element document `<root ...>...</root>` the way the
/// parser would (names local when bound, bindings recorded).
fn doc_with_root() -> Document {
    let mut doc = Document::new();
    doc.new_element(doc.root(), "root");
    doc
}

// ---- format=1 indentation ----

fn indent_opts() -> SaveOptions {
    SaveOptions {
        indent_format: true,
        ..Default::default()
    }
}

// ------------------------------------------------------------------
// The CDATA-section dump (xmlsave.c 2.11.9 :988-1010).
// ------------------------------------------------------------------

fn no_decl() -> SaveOptions {
    SaveOptions {
        omit_xml_declaration: true,
        ..Default::default()
    }
}

// ------------------------------------------------------------------
// The DOCTYPE line (transform.c:6137-6160 + xmlsave.c:666). Every expectation below is an oracle
// probed.
// ------------------------------------------------------------------

fn doctype_opts(public: Option<&str>, system: Option<&str>) -> SaveOptions {
    SaveOptions {
        doctype_public: public.map(str::to_string),
        doctype_system: system.map(str::to_string),
        ..Default::default()
    }
}

// ------------------------------------------------------------------
// The HTML dump core. Every expectation is an oracle probed (out.txt / out2.txt / out5.txt).
// `format` is `indent != 0` and the HTML branch indents BY DEFAULT, so structural probes use true.
// ------------------------------------------------------------------

fn h(doc: &Document, opts: &HtmlSaveOptions) -> String {
    String::from_utf8(serialize_html(doc, opts)).unwrap()
}

fn hf(doc: &Document) -> String {
    h(
        doc,
        &HtmlSaveOptions {
            doctype: None,
            format: true,
        },
    )
}

fn hn(doc: &Document) -> String {
    h(
        doc,
        &HtmlSaveOptions {
            doctype: None,
            format: false,
        },
    )
}

fn hdt(doc: &Document, public: Option<&str>, system: Option<&str>) -> String {
    h(
        doc,
        &HtmlSaveOptions {
            doctype: Some(HtmlDoctype {
                name: "html".to_string(),
                public: public.map(str::to_string),
                system: system.map(str::to_string),
            }),
            format: true,
        },
    )
}

// ------------------------------------------------------------------
// htmlSetMetaEncoding (HTMLtree.c:161-295). Probes B1-B12 in our probes.
// ------------------------------------------------------------------

/// Build a tree, run html_set_meta_encoding, dump it (format=1, no
/// doctype) — the save path's observable shape.
fn meta_dump(input: &[u8], encoding: &str) -> String {
    let mut doc = parse(input).unwrap();
    html_set_meta_encoding(&mut doc, encoding);
    hf(&doc)
}

// ------------------------------------------------------------------
// The XHTML DOCTYPE path (2.11.9 xmlsave.c xhtmlNodeDumpOutput).
// ------------------------------------------------------------------

const XH_STRICT: &str = "-//W3C//DTD XHTML 1.0 Strict//EN";
const META_UTF8: &str = "<meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\" />";

fn x(doc: &Document) -> String {
    s(doc, &doctype_opts(Some(XH_STRICT), None))
}

fn xenc(doc: &Document, encoding: &str) -> String {
    let mut o = doctype_opts(Some(XH_STRICT), None);
    o.encoding = Some(encoding.to_string());
    s(doc, &o)
}
