//! Reading files: XML, HTML and catalogs, with the behaviour of libxml2 2.11.9.
//!
//! The parser and the tree are our own; no XML crate is used, because every quirk has to match.
//!
//! * [`parser`]: XML with its DTD. Entry points are [`parse`] and [`parse_at`] with [`ParseOptions`];
//!   [`XSLT_PARSE_OPTIONS`] is what xsltproc uses for every document.
//! * [`dtd`]: what a DTD declares.
//! * [`html`]: the HTML parser behind `--html`.
//! * [`decode`]: which encoding a file has, and turning its bytes into text and back.
//! * [`eucjp`], [`iso2022jp`]: rules of single encodings.
//! * [`iso_tables`], [`jis_tables`], [`cp932_ext`]: generated tables.
//! * [`search`]: `--path`, the folders a missing file is looked for in.
//! * [`catalog`]: SGML and XML catalogs, `--catalogs`.

/// `XML_MAX_TEXT_LENGTH` (libxml2 2.11.9 parserInternals.h:41) — how long a text
/// node the PARSER builds may grow. xsltproc never sets XML_PARSE_HUGE, so the
/// 1e9 limit does not apply. The HTML reader has its own copy of the same
/// constant ([`html::ATTR_VALUE_MAX`] and `html::builder::TEXT_MAX`).
pub(crate) const TEXT_MAX: usize = 10_000_000;

pub(crate) mod byte_sets;
mod byte_tables;
pub mod catalog;
mod charset;
mod charset_tables;
mod conversion;
pub mod cp932_ext;
pub mod decode;
pub mod dtd;
mod escapes;
pub mod eucjp;
pub mod html;
pub mod iso2022jp;
pub mod iso_tables;
pub mod jis_tables;
mod multi;
mod multi_tables;
pub mod parser;
pub mod search;
pub mod sjis;
pub mod subset;
mod tscii;
mod utf7;
mod wide;
mod wide_tables;

pub use parser::{ParseOptions, XSLT_PARSE_OPTIONS, parse, parse_at};
