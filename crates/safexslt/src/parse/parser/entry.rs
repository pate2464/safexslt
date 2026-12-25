//! Entry points: options, decoding the bytes and running the parser (libxml2 parser.c, `xmlReadFile`).

use super::*;

/// xmlParse3986RelativeRef (uri-2.11.9.c:819-861) — the same productions
/// [`uri_relative`] accepts with, keeping the COMPONENTS instead of only the
/// end position. None when the string is not consumed (:852-855).
pub(super) fn parse_relative_ref(b: &[u8]) -> Option<RelativeRef> {
    parse_reference_parts(b, parse3986_path_no_scheme)
}

/// What follows the scheme and its colon (`xmlParse3986HierPart`, uri.c:763). Its first segment may
/// have a colon, as in `urn:a:b`.
pub(super) fn parse_hier_part(b: &[u8]) -> Option<RelativeRef> {
    parse_reference_parts(b, parse3986_path_rootless)
}

fn parse_reference_parts(
    b: &[u8],
    plain_path: fn(&[u8], usize) -> Option<usize>,
) -> Option<RelativeRef> {
    let mut i = 0usize;
    let mut server = None;
    let mut user = None;
    let mut port = 0i64;
    let hier_start: usize;
    let hier_end: usize;
    if byte_at(b, i) == b'/' && byte_at(b, i + 1) == b'/' {
        i += 2;
        let auth = authority_parts(b, i)?;
        i = auth.end;
        user = auth.user.map(|(s, e)| unescape_bytes(&b[s..e]));
        // An empty host leaves server NULL (:495-500).
        let host = unescape_bytes(&b[auth.host.0..auth.host.1]);
        server = (!host.is_empty()).then_some(host);
        port = auth.port.map(|(s, e)| port_value(&b[s..e])).unwrap_or(0);
        hier_start = i;
        hier_end = parse3986_path_abempty(b, i)?;
    } else if byte_at(b, i) == b'/' {
        hier_start = 0;
        hier_end = parse3986_path_absolute(b, i)?;
    } else if isa_pchar(b, i) {
        hier_start = 0;
        hier_end = plain_path(b, i)?;
    } else {
        // path-empty: nothing is consumed and uri->path stays NULL (:843-847).
        hier_start = 0;
        hier_end = 0;
    }
    let path = (hier_end > hier_start).then(|| unescape_bytes(&b[hier_start..hier_end]));
    let mut cursor = hier_end;
    let mut query_raw = None;
    if byte_at(b, cursor) == b'?' {
        let s = cursor + 1;
        cursor = parse3986_query(b, s);
        query_raw = Some(b[s..cursor].to_vec());
    }
    let mut fragment = None;
    if byte_at(b, cursor) == b'#' {
        let s = cursor + 1;
        cursor = parse3986_fragment(b, s);
        fragment = Some(unescape_bytes(&b[s..cursor]));
    }
    if cursor != b.len() {
        return None;
    }
    Some(RelativeRef {
        server,
        user,
        port,
        path,
        query_raw,
        fragment,
    })
}

/// Detect the encoding (BOM/leading bytes win over the declaration) and decode
/// `bytes` to UTF-8 text — the parse-time pipeline shared by the main document
/// and every external resource (each input carries its own encoding,
/// xmlDetectEncoding, parser.c:7070).
pub(super) fn decode_document(bytes: &[u8]) -> Result<Decoded, Error> {
    let sniffed = decode::detect(bytes)?;
    // The sniff wins, but libxml2 still PARSES the declaration and resolves its name
    // (parser.c:10603 → :10432-10435), so an unresolvable one is fatal even behind a BOM (probed:
    // rc 6). The scan starts AFTER the BOM the sniff strips — that is where the parser is. libxml2
    // DECODES with the sniffed encoder BEFORE the declaration is read (xmlDetectCharEncoding →
    // xmlSwitchEncoding installs it, parser.c:10718- 10733), so the declaration parser sees UTF-8
    // text: a UTF-16 document's `encoding="..."` is visible to libxml2 even though `<?xml` is
    // NUL-interleaved in the raw bytes. Decode the UTF-16 and scan THAT; a head that does not
    // decode falls back to the raw bytes.
    let declared = match sniffed.as_ref() {
        Some((enc, skip))
            if matches!(*enc, decode::Encoding::Utf16Le | decode::Encoding::Utf16Be) =>
        {
            match decode::decode(*enc, &bytes[*skip..]) {
                Ok(text) => scan_declared_encoding(&text),
                Err(_) => scan_declared_encoding(&bytes[*skip..]),
            }
        }
        Some((_, skip)) => scan_declared_encoding(&bytes[*skip..]),
        None => scan_declared_encoding(bytes),
    };
    let (encoding, skip) = decode::resolve_encoding(bytes, declared.as_deref())?;
    let mut decoded = Decoded::new(encoding, &bytes[skip..])?;
    decoded.unconverted = encoding == decode::Encoding::Utf8;
    decoded.marked = decoded.unconverted && skip > 0;
    Ok(decoded)
}

/// The text of a file, and what is wrong with its bytes.
#[derive(Default)]
pub(super) struct Decoded {
    pub text: String,
    /// The first bytes that are no UTF-8. The text goes on in ISO-8859-1 there, as libxml2 does
    /// after its message (parserInternals.c:841).
    pub wrong: Option<WrongBytes>,
    /// It starts with the byte order mark of UTF-8, which `text` lacks.
    pub marked: bool,
    /// The file ends within a character, which `text` lacks. This is its first byte.
    pub cut: Option<u8>,
    /// The bytes were read as they are, without an encoding from outside.
    pub unconverted: bool,
}

/// The place where a file stops being UTF-8.
pub(super) struct WrongBytes {
    /// Where it is, in characters of the file.
    pub at: usize,
    pub message: String,
    pub reported: bool,
}

impl Decoded {
    fn new(encoding: decode::Encoding, bytes: &[u8]) -> Result<Self, Error> {
        let no_text = |e| xml(&format!("invalid UTF-8: {e}"));
        let error = match std::str::from_utf8(bytes) {
            Err(e) if encoding == decode::Encoding::Utf8 => e,
            _ => {
                let text = String::from_utf8(decode::decode(encoding, bytes)?);
                let text = text.map_err(|e| no_text(e.utf8_error()))?;
                return Ok(Decoded {
                    text,
                    ..Decoded::default()
                });
            }
        };
        let (good, rest) = bytes.split_at(error.valid_up_to());
        let mut text = std::str::from_utf8(good).map_err(no_text)?.to_string();
        if error.error_len().is_none() {
            return Ok(Decoded {
                text,
                cut: rest.first().copied(),
                ..Decoded::default()
            });
        }
        // Surrogates and numbers past the last character are other errors.
        if decode::utf8_sequence(rest, 0).is_some() {
            return Err(no_text(error));
        }
        let mut message = "Input is not proper UTF-8, indicate encoding !".to_string();
        if let [a, b, c, d, ..] = rest {
            message += &format!("\nBytes: 0x{a:02X} 0x{b:02X} 0x{c:02X} 0x{d:02X}");
        }
        let at = text.chars().count();
        text.extend(rest.iter().map(|b| char::from(*b)));
        let wrong = Some(WrongBytes {
            at,
            message,
            reported: false,
        });
        Ok(Decoded {
            text,
            wrong,
            ..Decoded::default()
        })
    }
}

/// [`decode_document`] for the INPUT, honouring xsltproc's
/// `--encoding` hint. xsltproc.c:611-613 stores the argument in the `encoding`
/// global and :328-330 passes it to `xmlReadFile`/`xmlReadFd` instead of NULL,
/// and `xmlDoRead` (parser.c:14806-14826) then does two things:
///
/// 1. `ctxt->encoding = strdup(encoding)` — which SWITCHES OFF the leading-byte
///    and BOM detection, guarded by `ctxt->encoding == NULL` at parser.c:10718;
/// 2. when the name resolves, `xmlSwitchToEncoding` installs the handler BEFORE
///    anything is read, so the WHOLE buffer is converted with it.
///
/// "the WHOLE buffer" is only true up to the first READ CHUNK. A FILE input is read `MINLEN` = 4000
/// RAW bytes at a time (2.11.9 `xmlIO.c:79` + `:3191-3192`: the parser asks for INPUT_CHUNK=250,
/// which is clamped UP to MINLEN), and every chunk is converted with whichever handler is installed
/// when it is read. The declaration is parsed out of the FIRST chunk and swaps the handler for
/// everything read after it (`xmlParseEncodingDecl` → `xmlSwitchToEncoding` →
/// `xmlSwitchInputEncoding`, 2.11.9 parserInternals.c:1212-1227, which replaces `in->encoder` and
/// never re-converts what is already down the pipe). So for a file over 4000 bytes the HEAD is the
/// hint's encoding and the TAIL is the declaration's — probed (the boundary is exactly raw
/// offset 4000) and `probe2.py`/`probe3.py` (which declarations swap).
///
/// A name that resolves nothing installs no handler, but `ctxt->encoding` is set
/// anyway — so the sniff stays off and only the declaration can choose. Either
/// way the declaration's own name is still resolved by `xmlParseEncodingDecl`
/// and an unresolvable one is FATAL (2.11.9 parser.c:10434-10437). With no
/// handler installed the first chunk is read RAW and the switch re-converts the
/// unread part of it (parserInternals.c:1230-1308), so that road really does
/// decode the WHOLE file with the declaration and needs no chunking.
pub(super) const INPUT_CHUNK: usize = 4000;

/// `xmlParseEncodingDecl` (2.11.9 parser.c:10390-10419) never swaps the handler
/// for a declaration naming UTF-8/UTF8 ("UTF-8 encoding is handled natively")
/// or UTF-16/UTF16 ("the UTF-16 encoding switch has already taken place"). Every
/// other name goes through `xmlFindCharEncodingHandler` and DOES swap. The
/// comparison is `xmlStrcasecmp`, i.e. ASCII case-insensitive.
pub(super) fn declared_encoding_is_native(name: &str) -> bool {
    matches!(
        name.to_ascii_uppercase().as_str(),
        "UTF-8" | "UTF8" | "UTF-16" | "UTF16"
    )
}

pub(super) fn decode_document_hinted(bytes: &[u8], hint: Option<&str>) -> Result<Decoded, Error> {
    match hint.and_then(decode::input_handler) {
        Some(decode::InputHandler::Encode(encoding)) => {
            let cut = bytes.len().min(INPUT_CHUNK);
            // The declaration is scanned out of the DECODED head — the parser
            // sees decoded text, so a UTF-16 hint still finds it (probe4 U1).
            // A head that does not decode is not an error YET: when nothing
            // swaps, the whole file is decoded in one piece below and that is
            // what reports it.
            let head = decode::decode(encoding, &bytes[..cut]).ok();
            let declared = match head.as_ref().and_then(|text| scan_declared_encoding(text)) {
                Some(found) => Some(found),
                // The head did not decode. Fall back to the RAW bytes: the
                // declaration sits at the very start, far from whatever broke
                // the decode, and the judge still sees it (its UTF-8 handler is
                // a memcpy — parser.c's parser validates later). probed S3.
                None => scan_declared_encoding(bytes),
            };
            // The handler in force for everything read AFTER the first chunk;
            // `None` means the declaration did not swap it.
            let tail = match declared.as_deref() {
                // UTF-8/UTF-16 are handled natively: NO swap (2.11.9
                // parser.c:10390-10419), so the hint keeps converting.
                Some(name) if declared_encoding_is_native(name) => None,
                Some(name) => match decode::input_handler(name) {
                    Some(decode::InputHandler::Encode(enc)) => Some(enc),
                    // "HTML" converts nothing (2.11.9 encoding.c:1362 +
                    // :2058-2062), so the tail read fails. probed: a file over
                    // the chunk is rc 6 (P1), a small one is fine (P1b).
                    Some(decode::InputHandler::Broken) => {
                        if cut < bytes.len() {
                            return Err(unsupported_encoding(name));
                        }
                        None
                    }
                    None => return Err(unsupported_encoding(name)),
                },
                None => None,
            };
            match tail {
                // The hint converted the first chunk; the declaration's handler
                // takes over for everything read after it.
                Some(enc) if cut < bytes.len() => {
                    let mut out = decode::decode(encoding, &bytes[..cut])?;
                    out.extend_from_slice(&decode::decode(enc, &bytes[cut..])?);
                    Decoded::new(decode::Encoding::Utf8, &out)
                }
                // No swap: the hint converts the WHOLE file, and it has to be
                // decoded in ONE piece — a multi-byte sequence may straddle
                // offset 4000, and the C road has no boundary there either (the
                // same handler converts every chunk). probed: hint UTF-8 + a
                // UTF-8 declaration over a straddling 3-byte sequence.
                _ => Decoded::new(encoding, bytes),
            }
        }
        Some(decode::InputHandler::Broken) => Err(unsupported_encoding(hint.unwrap_or_default())),
        None => {
            // No handler: the sniff is off, the declaration still chooses.
            let declared = scan_declared_encoding(bytes);
            let encoding = match declared.as_deref() {
                Some(name) if declared_encoding_is_native(name) => decode::Encoding::Utf8,
                Some(name) => match decode::input_handler(name) {
                    Some(decode::InputHandler::Encode(enc)) => enc,
                    // an unresolvable name, or "HTML"'s handler that converts
                    // nothing — both leave the document unreadable
                    _ => return Err(unsupported_encoding(name)),
                },
                None => decode::Encoding::Utf8,
            };
            Decoded::new(encoding, bytes)
        }
    }
}

/// The `XML_ERR_UNSUPPORTED_ENCODING` fatal — "Unsupported encoding %s"
/// (parser.c:10433). Its text is never compared, only that the document is
/// rejected.
pub(super) fn unsupported_encoding(name: &str) -> Error {
    xml(&format!("Unsupported encoding {name}"))
}

// ---------------------------------------------------------------------------
// Parse options
// ---------------------------------------------------------------------------

/// Parser options mirroring the libxml2 `xmlParserOption` bits xsltproc sets.
/// [`XSLT_PARSE_OPTIONS`] (libxslt/xslt.h:54) is the set every document
/// xsltproc parses with; the difftest oracle passes the same four
/// (harness/difftest.py:81: resolve_entities/load_dtd/attribute_defaults/
/// strip_cdata).
///
/// What the parser honours (2.11.9 — the oracle's libxml2):
/// * `dtdload` gates loading the external subset (xmlSAX2ExternalSubset,
///   SAX2.c:377: `loadsubset != 0`) — without it the DOCTYPE is still parsed
///   but the SYSTEM file is never read. External PEs and general entities are
///   NOT gated: libxml2's PE gate (parser.c:7986-7991) skips an external PE
///   only when NOENT, DTDVALID, DTDLOAD, DTDATTR and replaceEntities are ALL
///   absent, and the general-entity substitution path (xmlParseReference under
///   NOENT) has no DTDLOAD gate — under XSLT_PARSE_OPTIONS they load anyway.
/// * `dtdattr` gates inserting PLAIN ATTLIST defaults (SAX2.c:2372:
///   `nb_attributes -= nb_defaulted` when XML_COMPLETE_ATTRS is clear).
///   Namespace defaults are pushed unconditionally (parser.c:9527-9550 has no
///   gate — they go into the namespace table, not the atts array).
///
/// `noent` and `nocdata` are always effectively on: libxml2 without NOENT
/// keeps entity references as XML_ENTITY_REF_NODE children, and without
/// NOCDATA stores XML_CDATA_SECTION_NODE nodes (xmlsave.c:1138 re-emits them),
/// but our tree has neither node kind — it expands entities and merges CDATA
/// into text unconditionally, which IS the NOENT+NOCDATA behaviour. xsltproc
/// always sets both, so the CLI is unaffected; a future consumer needing the
/// off-paths would need those node kinds in tree.rs first.
#[derive(Debug, Clone, Copy)]
pub struct ParseOptions {
    /// NOENT — expand entity references into the tree (always on, see above).
    pub noent: bool,
    /// DTDLOAD — load the external subset from disk.
    pub dtdload: bool,
    /// DTDATTR — insert plain ATTLIST default attributes.
    pub dtdattr: bool,
    /// NOCDATA — merge CDATA sections into text nodes (always on, see above).
    pub nocdata: bool,
    /// NONET: the bit decides which loader rows a failed
    /// external-subset load leaves (refusal vs the plain http row). It lives in
    /// the CLI's `options` global and reaches `xmlCreateURLParserCtxt` (the
    /// positionals) and `xsltSetCtxtParseOptions` (the `document()` road), but
    /// NOT the fixed `XSLT_PARSE_OPTIONS` of the import/include and XInclude
    /// roads — so this const carries `false` and only the CLI's set may set it.
    pub nonet: bool,
    /// HUGE: xsltproc's `--huge` (xsltproc.c:736-738 `options |=
    /// XML_PARSE_HUGE`), the one bit of the set that relaxes a limit our parser
    /// models. libxml2 2.11.9 drops the element-depth cap, raises the stacked
    /// entity inputs and the content-declaration depth (see
    /// [`Parser::entity_limit`] and [`Parser::parse_children_content`]). It is
    /// WIPED by `--novalid` / `--nodtdattr`, which ASSIGN the set.
    pub huge: bool,
    /// NODICT: xsltproc's `--nodict` (xsltproc.c:620-622, OR'd back
    /// in at :763-764 AFTER the `--novalid` / `--nodtdattr` ASSIGN, so it
    /// survives). libxml2's string dictionary is a memory optimisation with no
    /// output difference, and our tree stores every name and value itself, so
    /// nothing here reads the bit — it is carried so the modelled `options`
    /// global is complete (and a future host exchange can see it).
    pub nodict: bool,
    /// Read this file alone: a reference to a general entity leaves nothing in the tree, and external
    /// parameter entities are not read (parser.c:7962). That is what the catalogs of libxml2 do, whose
    /// parser has none of the options.
    pub alone: bool,
}

/// The exact option set xsltproc uses for every document it parses
/// (libxslt/xslt.h:54): `NOENT | DTDLOAD | DTDATTR | NOCDATA`. The NONET bit is
/// NOT in this set (xslt.h:54 names no NONET) — the import/include and XInclude
/// roads parse with it and never answer the refusal row.
pub const XSLT_PARSE_OPTIONS: ParseOptions = ParseOptions {
    noent: true,
    dtdload: true,
    dtdattr: true,
    nocdata: true,
    nonet: false,
    // Neither CLI bit: the import/include and XInclude roads parse with this
    // fixed set (documents.c:449, xslt.c:6794, imports.c:163), which names no
    // NONET, HUGE or NODICT bit.
    huge: false,
    nodict: false,
    alone: false,
};

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// The upper bound on the parser's up-front arena reservation (node count) —
/// see the reserve in [`parse_with_dtd_at`]. 262 144 nodes ≈ 37 MB of arena,
/// reached only by inputs over ~4 MB of characters.
const ARENA_RESERVE_CAP: usize = 1 << 18;

/// Parse `bytes` into a [`Document`] with [`XSLT_PARSE_OPTIONS`] and no base
/// URI, rejecting anything libxml2 would reject as not well-formed. Without a
/// base URI, external subsets and entities resolve relative to the working
/// directory (libxml2 opens them with a NULL base, uri.c:1986-1992).
pub fn parse(bytes: &[u8]) -> Result<Document, Error> {
    Ok(parse_with_dtd(bytes)?.0)
}

/// Parse `bytes` as the document at `base_uri` — the URI external subsets and
/// entities resolve against — with `opts`. xsltproc passes the
/// stylesheet/input file paths and [`XSLT_PARSE_OPTIONS`].
pub fn parse_at(
    bytes: &[u8],
    base_uri: Option<&str>,
    opts: ParseOptions,
) -> Result<Document, Error> {
    Ok(parse_with_dtd_at(bytes, base_uri, opts, None)?.0)
}

/// [`parse_at`] with xsltproc's `--encoding` hint (xsltproc.c:611-613,
/// :328-330). Only the INPUT documents get one: the stylesheet is read by
/// `xmlReadFile(argv[i], NULL, options)` (:818) and every external resource by
/// libxslt's own loader, neither of which sees the flag.
pub fn parse_at_encoded(
    bytes: &[u8],
    base_uri: Option<&str>,
    opts: ParseOptions,
    encoding: Option<&str>,
) -> Result<Document, Error> {
    Ok(parse_with_dtd_at(bytes, base_uri, opts, encoding)?.0)
}

/// Like [`parse`], but also returns the [`Dtd`] declarations gathered from the
/// internal and external subsets.
pub(crate) fn parse_with_dtd(bytes: &[u8]) -> Result<(Document, Dtd), Error> {
    parse_with_dtd_at(bytes, None, XSLT_PARSE_OPTIONS, None)
}

impl Parser {
    /// A parser at the start of a document.
    pub(super) fn new(input: Vec<char>, file_uri: Option<String>, opts: ParseOptions) -> Parser {
        Parser {
            doc: Document::new(),
            limit: input.len(),
            last_input: 0,
            input,
            pos: 0,
            open: Vec::new(),
            ns_stack: Vec::new(),
            dtd: Dtd::default(),
            standalone: false,
            prolog: Prolog::default(),
            opts,
            // xmlParseDocument sets the default version when there is no XML
            // declaration (2.11.9 parser.c:10758) — probed: a declaration-less
            // document still fails VERSION_MISMATCH against an entity "1.1".
            doc_version: "1.0".to_string(),
            file_uri,
            ext_id: None,
            // The main document input is not external (ctxt->external = 0 until
            // xmlParseExternalSubset sets it on the subset's own input, parser.c:7033).
            in_ext_subset: false,
            pe_stack: Vec::new(),
            pe_folded: HashSet::new(),
            context: Context::of_document(),
            waiting: Vec::new(),
            entity_nodes: HashMap::new(),
            entity_ids: HashMap::new(),
            file_place: None,
            uncounted: None,
            // libxml2 starts every input at line 1 (SAX2.c:337, parser.c's
            // xmlCreateEntityInput/xmlNewInputStream zero-fill and the first LF
            // bumps to 2 — the document input is initialised to 1).
            line_anchor: 0,
            line_base: 1,
            line_outer: Vec::new(),
            diag: Vec::new(),
            ns_flushed: 0,
            diag_kept: false,
            in_dtd: false,
            expanded_text: Vec::new(),
            wrong_bytes: None,
            declaration_decides: false,
            shown_from: 0,
            runs_out: None,
            in_entity_decl: false,
            marked: false,
            cut: None,
            unconverted: false,
            tag_atts: Vec::new(),
            tag_ns_defs: Vec::new(),
            tag_ns_seen: Vec::new(),
        }
    }
}

pub(crate) fn parse_with_dtd_at(
    bytes: &[u8],
    base_uri: Option<&str>,
    opts: ParseOptions,
    encoding: Option<&str>,
) -> Result<(Document, Dtd), Error> {
    // libxml2 canonicalizes every file input's path (parser-2.11.9.c:12211), so a
    // Windows backslash path becomes `file:/Drive:/...`.
    let canon_base = base_uri.map(canonic_path);
    let wide = matches!(
        decode::detect(bytes),
        Ok(Some((
            decode::Encoding::Utf16Le | decode::Encoding::Utf16Be,
            _
        )))
    );
    let declaration_decides = match encoding {
        Some(hint) => decode::input_handler(hint).is_none(),
        None => !wide,
    };
    let decoded = match encoding {
        Some(hint) => decode_document_hinted(bytes, Some(hint)),
        None => decode_document(bytes),
    };
    let decoded = match decoded {
        Err(e) => {
            if let Some((text, cut)) = cut::text_before(bytes, encoding) {
                let mut parser = Parser::new(text.chars().collect(), canon_base.clone(), opts);
                parser.runs_out = Some(cut);
                parser.declaration_decides = declaration_decides;
                let failed = parser.parse_document().and_then(|()| {
                    parser.pos = parser.input.len();
                    parser.look()
                });
                return Err(parser.diag_error(failed.err().unwrap_or(e)));
            }
            // The declaration of a wide document is read after its conversion.
            let converted = match decode::detect(bytes) {
                Ok(Some((enc, skip))) if wide => decode::decode(enc, &bytes[skip..]).ok(),
                _ => None,
            };
            let bytes = converted.as_deref().unwrap_or(bytes);
            let declared = scan_declared_encoding(bytes);
            let refused = |e: &Error, name: &String| matches!(e, Error::Xml(m) if m.to_lowercase().starts_with("unsupported encoding") && m.ends_with(name));
            let Some(name) = declared.filter(|name| refused(&e, name)) else {
                return Err(e);
            };
            // The declaration itself is ASCII, so it can be read to find the place.
            let input = bytes.iter().map(|b| char::from(*b)).collect();
            let mut parser = Parser::new(input, canon_base.clone(), opts);
            match parser.refuse_encoding(&name) {
                Some(e) => return Err(e),
                None => Decoded {
                    text: String::from_utf8_lossy(bytes).into_owned(),
                    ..Decoded::default()
                },
            }
        }
        Ok(decoded) => decoded,
    };

    let mut parser = Parser::new(decoded.text.chars().collect(), canon_base.clone(), opts);
    parser.file_place = pieces::FilePlace::new(&decoded.text, bytes);
    parser.wrong_bytes = decoded.wrong;
    parser.declaration_decides = declaration_decides;
    parser.marked = decoded.marked;
    parser.cut = decoded.cut;
    parser.unconverted = decoded.unconverted;
    // Reserve the node arena up front. Vec doubling re-copies the WHOLE arena
    // on every growth (~2x the final size in memcpy for a stylesheet closure,
    // plus the allocator churn), and the node count tracks the input size —
    // the DocBook include closure measures ~19 chars/node, so chars/16 lands near the final size for markup-
    // dense files. Over-reserving costs one allocation and transient memory;
    // under-reserving still falls back to doubling. The cap keeps a huge input
    // from reserving hundreds of MB it may never use.
    parser
        .doc
        .nodes
        .reserve((parser.input.len() / 16).min(ARENA_RESERVE_CAP));
    // A site whose libxml2 text is ported answers
    // [`Error::XmlBlock`]: the code is unchanged, and the block's rows come with
    // it so the CLI can print them BEFORE its own `cannot parse` / `unable to parse`.
    if let Err(e) = parser.parse_document() {
        return Err(parser.diag_error(e));
    }
    // A document that is only NAMESPACE-bad still PARSES (probes N1/N2/N4: rc 0 with real output),
    // so [`Parser::diag_error`] never runs and its `namespace error :` rows have to reach the sink
    // HERE, while the load is still running — every road (the stylesheet, the input, an
    // import/include, `document()`, XInclude) shares this one point. Probed N10/N11 and `probe2.py`
    // P7: the block lands BEFORE the caller's own lines.
    parser.flush_ns_rows();
    // In libxml2 the entity tables belong to the DOCUMENT
    // (doc->intSubset->entities / doc->extSubset->entities, reachable through
    // xmlGetDocEntity) — copy them (plus the standalone gate) onto the tree
    // so unparsed-entity-uri() can consult them at transform time.
    parser.doc.entities = parser.dtd.entities.clone();
    parser.doc.ext_entity_names = parser.dtd.ext_entity_names.clone();
    // The external subset's OWN table rides along too — the
    // entity merge scans it separately (:1230-1245), and a name the internal
    // subset already declared is still IN it.
    parser.doc.ext_entities = parser.dtd.ext_entities.clone();
    parser.doc.standalone = parser.standalone;
    parser.prolog.version = parser.doc_version.clone();
    parser.doc.prolog = Some(Arc::new(parser.prolog));
    // `doc->intSubset->attributes` / `doc->extSubset->attributes`
    // belong to the DOCUMENT too — `xmlHasProp` reads them off `node->doc`, so
    // the XInclude property lookup must see them at transform time.
    parser.doc.attr_defaults = parser.dtd.attr_defaults.clone();
    // Every base-URI walk and libxslt's document cache key on `doc->URL`, so it has to be a URI
    // (SAX2.c:1009), which the name of a file with a space in it is not.
    parser.doc.url = canon_base.as_deref().map(document_url);
    Ok((parser.doc, parser.dtd))
}

/// Leniently extract the `encoding="..."` value from an XML declaration at byte 0
/// (the equivalent of what `xmlParseEncodingDecl` would read; the encoding itself
/// is resolved by [`decode::resolve_encoding`]).
///
/// The scan stops at the declaration's `?>`: an `encoding=` attribute ANYWHERE
/// ELSE in the document is not a pseudo-attribute and must not choose the
/// encoding. Without that bound a short stylesheet such as
/// `<?xml ...?>\n<xsl:stylesheet>…<xsl:output encoding="UTF-16"/>…` decoded
/// itself as UTF-16 and died with DOCUMENT_EMPTY.
pub(super) fn scan_declared_encoding(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 6 || &bytes[0..5] != b"<?xml" || !is_blank_byte(bytes[5]) {
        return None;
    }
    let mut limit = bytes.len().min(6 + 200);
    // Bound the scan by the end of the declaration (the first `?>`).
    for i in 6..limit.saturating_sub(1) {
        if bytes[i] == b'?' && bytes[i + 1] == b'>' {
            limit = i;
            break;
        }
    }
    let mut i = 6;
    while i + 8 <= limit {
        if &bytes[i..i + 8] == b"encoding" {
            let mut j = i + 8;
            while j < limit && is_blank_byte(bytes[j]) {
                j += 1;
            }
            if j < limit && bytes[j] == b'=' {
                j += 1;
                while j < limit && is_blank_byte(bytes[j]) {
                    j += 1;
                }
                if j < limit && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    j += 1;
                    let start = j;
                    while j < limit && bytes[j] != quote {
                        j += 1;
                    }
                    if j > start && j < limit && is_enc_name(&bytes[start..j]) {
                        return Some(String::from_utf8_lossy(&bytes[start..j]).into_owned());
                    }
                }
            }
        }
        i += 1;
    }
    None
}

pub(super) fn is_enc_name(raw: &[u8]) -> bool {
    match raw.first() {
        Some(b) if b.is_ascii_alphabetic() => {}
        _ => return false,
    }
    raw.iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'.' || *b == b'_' || *b == b'-')
}
