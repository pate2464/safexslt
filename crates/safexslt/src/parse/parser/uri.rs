//! URIs: parsing, resolving against a base, and writing them back (libxml2 uri.c).

use super::*;

impl Parser {
    /// The URI of the file being parsed at `pos` — the innermost spliced file,
    /// or the pass's own file URI (SAX2.c:570-582 picks the innermost input
    /// that has a filename; an internal-PE splice carries that file's URI, so
    /// a None frame URI means the whole chain is base-less).
    pub(super) fn current_file_uri(&self) -> Option<&str> {
        match self.pe_stack.last() {
            Some(f) => f.uri.as_deref(),
            None => self.file_uri.as_deref(),
        }
    }
}

// ---------------------------------------------------------------------------
// External resources: URI resolution and file loading
// ---------------------------------------------------------------------------

/// XML_MAX_URI_LENGTH (parser.h:11) — ids and resolved URIs longer than this
/// are RESOURCE_LIMIT fatals in xmlSAX2ResolveEntity (SAX2.c:417-435).
pub(super) const MAX_URI_LENGTH: usize = 2000;

/// A URI scheme prefix: ALPHA *(ALPHA/DIGIT/'+'/'-'/'.') ':' (RFC 3986;
/// `xmlParse3986Scheme`).
///
/// A Windows drive letter IS such a scheme in the ORACLE's libxml2 **2.11.9**
/// (uri-2.11.9.c:214 has no drive-letter exemption), so `"C:/x.dtd"` parses as
/// scheme `"C"` and `xmlBuildURI` returns it VERBATIM (:1932-1938) — and the
/// loader then opens it as a Windows path.
///
/// libxml2 **2.16.0**'s `LIBXML_WINPATH_ENABLED` removes exactly that exemption
/// (`xmlParse3986Scheme`, uri.c:232-238) and re-resolves drive-letter references as FILESYSTEM
/// paths instead (`xmlIsAbsolutePath` :1843, `xmlBuildURISafe`'s shortcut :2027-2042). **Not
/// ported** — the feature does not exist in the oracle's version, and where it does fire it
/// produces the same string anyway (an absolute reference resolves to itself). Probed.
pub(super) fn has_uri_scheme(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.') {
            return false;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// URI-reference acceptance: libxml2's xmlParseURI
// ---------------------------------------------------------------------------

/// `xmlParseURI` acceptance (uri.c:948 → `xmlParse3986URIReference` :913,
/// 2.11.9): a reference is valid when the ABSOLUTE production or the RELATIVE
/// production consumes the whole string. Two ERROR-level sites report failures
/// and the oracle rejects them in the document: entity SYSTEM ids
/// (parser.c:5447/5511 `xmlErrMsgStr(XML_ERR_INVALID_URI)`) and
/// namespace-declaration URIs (parser.c:9323/9407 `xmlNsErr(XML_WAR_NS_URI)`,
/// probes 33/36/37/59). All character classes are ASCII-only
/// (uri.c:152-200): a non-ASCII character stops consumption and leaves the
/// reference invalid (probe 36: `urn:café` rejected).
pub(crate) fn uri_reference_is_valid(s: &str) -> bool {
    let b = s.as_bytes();
    uri_absolute(b).is_some() || uri_relative(b).is_some()
}

/// Whether a valid reference has a scheme (`uri->scheme != NULL`).
pub(crate) fn uri_has_scheme(s: &str) -> bool {
    uri_absolute(s.as_bytes()).is_some()
}

/// xmlURIEscapeStr (2.11.9 uri.c:1690): percent-escape every byte that is not
/// '@', not ISA_UNRESERVED, and not in `list` — UPPERCASE hex digits, no
/// zero padding, byte-by-byte (a multi-byte character becomes several refs).
/// The empty string returns as-is (the `str[0] == 0` early return).
pub(crate) fn uri_escape_str(s: &str, list: &str) -> String {
    let mut out = String::with_capacity(s.len() + 20);
    for &c in s.as_bytes() {
        if c == b'@' || isa_unreserved(c) || list.contains(c as char) {
            out.push(c as char);
        } else {
            out.push('%');
            out.push(char::from(b"0123456789ABCDEF"[(c >> 4) as usize]));
            out.push(char::from(b"0123456789ABCDEF"[(c & 0xF) as usize]));
        }
    }
    out
}

/// A parsed URI REFERENCE without a scheme — the components
/// [`xmlParse3986RelativeRef`](uri-2.11.9.c:819-861) fills in. xmlCreateURI
/// leaves `cleanup == 0` (:1035-1043), so the parser UNESCAPES every component
/// ([`xmlURIUnescapeString`](uri-2.11.9.c:1580)) — that is what makes
/// [`xmlSaveUri`] able to change the string at all.
pub(super) struct RelativeRef {
    /// `uri->server` — NULL when the host region is empty (uri-2.11.9.c:497).
    pub(super) server: Option<Vec<u8>>,
    /// `uri->user` — set only when the authority carries a '@' (:381-386).
    pub(super) user: Option<Vec<u8>>,
    /// `uri->port`; PORT_EMPTY (0) when there is none (:38). [`split_reference`] sets
    /// PORT_EMPTY_SERVER (-1).
    pub(super) port: i64,
    /// `uri->path` — NULL for the path-empty production (:843-847) and whenever
    /// the path region is empty (:604-612, `*str != cur`).
    pub(super) path: Option<Vec<u8>>,
    /// `uri->query_raw` — the RAW bytes; xmlSaveUri prefers it and emits it
    /// VERBATIM (:1262-1277). Non-NULL as soon as a '?' was seen, even empty.
    pub(super) query_raw: Option<Vec<u8>>,
    /// `uri->fragment` — unescaped (:264-269).
    pub(super) fragment: Option<Vec<u8>>,
}

/// The pieces of an authority as BYTE RANGES (uri-2.11.9.c:521-544): the
/// userinfo (only when the trailing '@' is there — a run without '@' is
/// discarded, :531-532), the host and the port.
pub(super) struct AuthorityParts {
    pub(super) end: usize,
    pub(super) user: Option<(usize, usize)>,
    pub(super) host: (usize, usize),
    pub(super) port: Option<(usize, usize)>,
}

pub(super) fn authority_parts(b: &[u8], i: usize) -> Option<AuthorityParts> {
    let saved = i;
    let mut j = i;
    while isa_unreserved(byte_at(b, j))
        || isa_pct(b, j)
        || isa_sub_delim(byte_at(b, j))
        || byte_at(b, j) == b':'
    {
        j += 1;
    }
    let mut user = None;
    if byte_at(b, j) == b'@' {
        user = Some((saved, j));
        j += 1;
    } else {
        // A userinfo run without its '@' is DISCARDED (uri-2.11.9.c:531-532).
        j = saved;
    }
    let host_start = j;
    let host_end = parse3986_host(b, j)?;
    let mut end = host_end;
    let mut port = None;
    if byte_at(b, end) == b':' {
        let ps = end + 1;
        end = parse3986_port(b, ps)?;
        port = Some((ps, end));
    }
    Some(AuthorityParts {
        end,
        user,
        host: (host_start, host_end),
        port,
    })
}

/// IS_UNRESERVED (uri-2.11.9.c:100-126) — alphanum plus IS_MARK, which is
/// WIDER than [`isa_unreserved`]: it also has '!' '*' '\'' '(' ')'.
pub(super) fn is_unreserved_mark(c: u8) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
        )
}

/// IS_RESERVED (uri-2.11.9.c:117-121).
pub(super) fn is_reserved_mark(c: u8) -> bool {
    matches!(
        c,
        b';' | b'/' | b'?' | b':' | b'@' | b'&' | b'=' | b'+' | b'$' | b',' | b'[' | b']'
    )
}

/// xmlSaveUri's path loop (uri-2.11.9.c:1242-1260): keep unreserved, '/', ';',
/// '@', '&', '=', '+', '$', ',' — EVERYTHING ELSE is percent-escaped, and the
/// slash is KEPT, which is why a decoded "%2F" turns into a real separator.
pub(super) fn path_keep(c: u8) -> bool {
    is_unreserved_mark(c) || matches!(c, b'/' | b';' | b'@' | b'&' | b'=' | b'+' | b'$' | b',')
}

/// xmlSaveUri's fragment loop (:1304-1320): unreserved or reserved.
pub(super) fn fragment_keep(c: u8) -> bool {
    is_unreserved_mark(c) || is_reserved_mark(c)
}

/// xmlSaveUri's userinfo loop (:1141-1152): unreserved, ';', ':', '&', '=',
/// '+', '$', ',' — no '/' and no '@' (the separator is emitted separately).
pub(super) fn user_keep(c: u8) -> bool {
    is_unreserved_mark(c) || matches!(c, b';' | b':' | b'&' | b'=' | b'+' | b'$' | b',')
}

/// The UPPERCASE, zero-free `%XX` of xmlSaveUri's escape arms (:1123, :1154,
/// :1209, :1256, :1297, :1323). Every kept byte is ASCII (all the keep-sets
/// are), so `c as char` never invents a character; an escaped byte becomes
/// three ASCII bytes and the result is pure ASCII.
pub(super) fn escape_component(out: &mut String, bytes: &[u8], keep: fn(u8) -> bool) {
    for &c in bytes {
        if keep(c) {
            out.push(c as char);
        } else {
            out.push('%');
            out.push(char::from(b"0123456789ABCDEF"[(c >> 4) as usize]));
            out.push(char::from(b"0123456789ABCDEF"[(c & 0xF) as usize]));
        }
    }
}

/// xmlSaveUri (uri-2.11.9.c:1075-1330). `scheme` is the reference's scheme
/// INCLUDING its ':' (`file:`), or None for a reference without one — the only
/// shape a missing base leaves (a scheme-bearing reference is
/// xmlStrdup'd verbatim, :1932-1938). The opaque arm (:1108-1128) is dead here:
/// `uri->opaque` is only set by the ABSOLUTE production.
///
/// The scheme reaches the PATH branch, which has one exception
/// (:1221-1241) — "the colon in file:///d: should not be escaped or Windows
/// accesses fail later": a `file:` URI whose path starts `/X:` copies those three
/// bytes VERBATIM. Without it `save_reference("file:/C:/sub")` answers
/// `file:/C%3A/sub`, which is neither the document's URL nor an openable name.
pub(super) fn save_relative_ref(scheme: Option<&str>, r: &RelativeRef) -> String {
    let mut out = String::new();
    // :1130-1180 — the "//" is emitted when a server OR a port is present.
    if r.server.is_some() || r.port != 0 {
        out.push_str("//");
        if let Some(user) = &r.user {
            escape_component(&mut out, user, user_keep);
            out.push('@');
        }
        // The server is copied VERBATIM — "/* TODO: escaping? */" (:1170). A
        // %XX inside the host can decode to a non-ASCII byte, which a String
        // cannot hold; lossy here (D5). Unobservable: such a name never opens.
        if let Some(server) = &r.server {
            out.push_str(&String::from_utf8_lossy(server));
        }
        if r.port > 0 {
            out.push(':');
            out.push_str(&r.port.to_string());
        }
    }
    if let Some(path) = &r.path {
        // :1227-1241 — the `file:`-drive exception: "/X:" is copied as-is.
        let mut p: &[u8] = path;
        if scheme == Some("file:")
            && p.len() >= 3
            && p[0] == b'/'
            && p[1].is_ascii_alphabetic()
            && p[2] == b':'
        {
            out.push('/');
            out.push(p[1] as char);
            out.push(':');
            p = &p[3..];
        }
        escape_component(&mut out, p, path_keep);
    }
    if let Some(query) = &r.query_raw {
        out.push('?');
        out.push_str(&String::from_utf8_lossy(query));
    }
    if let Some(fragment) = &r.fragment {
        out.push('#');
        escape_component(&mut out, fragment, fragment_keep);
    }
    out
}

/// The name of the file an `xsl:document` writes (transform.c:3468-3477): its `href` resolved against the `-o` file,
/// which is a URI already (`xmlCanonicPath`, xsltproc.c:575). An `href` that is no URI reference is tried again with
/// its special characters escaped, so `p<2.xml` writes `p%3C2.xml`.
pub(crate) fn compute_filename_with_base(url: &str, base: Option<&str>) -> Option<String> {
    build_uri(url, base).or_else(|| build_uri(&uri_escape_str(url, ":/.?,"), base))
}

/// The scheme and its ':' a URI reference carries (uri-2.11.9.c:962-984
/// `xmlParse3986Scheme`), or 0 when there is none — the same acceptance
/// [`has_uri_scheme`] reports, as a LENGTH. xmlSaveUri re-emits the scheme
/// VERBATIM (:1093-1107) and xmlBuildURI copies it into `res` (:2011-2012), so
/// the prefix survives the merge untouched.
pub(super) fn scheme_len(b: &[u8]) -> usize {
    if !byte_at(b, 0).is_ascii_alphabetic() {
        return 0;
    }
    let mut i = 1;
    while byte_at(b, i).is_ascii_alphanumeric() || matches!(byte_at(b, i), b'+' | b'-' | b'.') {
        i += 1;
    }
    if byte_at(b, i) == b':' { i + 1 } else { 0 }
}

/// The scheme with its colon, and the rest, of a reference that [`uri_reference_is_valid`] accepts.
fn split_reference(s: &str) -> Option<(&str, RelativeRef)> {
    let (scheme, rest) = s.split_at(scheme_len(s.as_bytes()));
    let mut parsed = if scheme.is_empty() {
        parse_relative_ref(rest.as_bytes())?
    } else {
        parse_hier_part(rest.as_bytes())?
    };
    if !scheme.is_empty() && rest.starts_with("//") && parsed.server.is_none() && parsed.port == 0 {
        // PORT_EMPTY_SERVER (uri.c:779): it keeps the slashes of `file:///x`.
        parsed.port = -1;
    }
    Some((scheme, parsed))
}

/// `xmlSaveUri` on a string [`uri_reference_is_valid`] accepts (uri.c:1075-1330): the scheme stays as it is, the other
/// parts are unescaped by the parser and escaped again.
pub(crate) fn save_reference(s: &str) -> Option<String> {
    let (scheme, parsed) = split_reference(s)?;
    Some(format!(
        "{scheme}{}",
        save_relative_ref(Some(scheme), &parsed)
    ))
}

/// Steps 2 to 7 of `xmlBuildURI` (uri.c:1975-2141), for a reference without a scheme and a base that are both valid.
///
/// They work on the unescaped parts, so `%2Fabs` is an absolute path. A reference without a path and a server names
/// the current document: `#f` with the base `out.xml` is `out.xml#f`.
pub(super) fn merge_and_save(reference: &str, base: &str) -> String {
    let (Some(mut r), Some((scheme, mut b))) = (
        parse_relative_ref(reference.as_bytes()),
        split_reference(base),
    ) else {
        return reference.to_string(); // The caller has checked both.
    };
    // Step 2 (:1978-2001) — the reference to the current document. The base's
    // query is inherited unless the reference has one, its fragment never.
    if r.path.is_none() && r.server.is_none() && r.port == 0 {
        let mut res = b;
        if let Some(query) = r.query_raw {
            res.query_raw = Some(query);
        }
        res.fragment = r.fragment;
        return format!("{scheme}{}", save_relative_ref(Some(scheme), &res));
    }
    // Step 3 (:2011-2026) — the scheme is the base's (in `scheme`), the query and
    // the fragment are the reference's. Step 4 (:2029-2055) — the reference's
    // authority wins when it has one, and then its path is used AS-IS.
    let mut res = RelativeRef {
        server: None,
        user: None,
        port: 0,
        path: None,
        query_raw: r.query_raw.take(),
        fragment: r.fragment.take(),
    };
    if r.server.is_some() || r.port != 0 {
        res.server = r.server.take();
        res.user = r.user.take();
        res.port = r.port;
        res.path = r.path.take();
        return format!("{scheme}{}", save_relative_ref(Some(scheme), &res));
    }
    // Step 4's else (:2050-2055) — the base's authority is inherited.
    res.server = b.server.take();
    res.user = b.user.take();
    res.port = b.port;
    // Step 5 (:2060-2066) — an ABSOLUTE-path reference replaces the base's path.
    if r.path.as_deref().is_some_and(|p| p.first() == Some(&b'/')) {
        res.path = r.path.take();
        return format!("{scheme}{}", save_relative_ref(Some(scheme), &res));
    }
    // Step 6 (:2074-2131) — all but the LAST segment of the base's path, then the
    // reference's path, then xmlNormalizeURIPath (:2133). The C scans for '/'
    // ONLY here (:2088-2091), and so does its normaliser: a byte
    // a `%5C` escape decodes to DOES survive the parse into a component (the
    // scan accepts `%XX` and unescapes after it, uri-2.11.9.c:740), so the
    // walk is [`normalize_uri_path`], and
    // the join stays in BYTES (the lossy String round trip turned `%E9` into
    // U+FFFD).
    let mut joined: Vec<u8> = Vec::new();
    if let Some(bp) = &b.path {
        let dir = bp.iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1);
        joined.extend_from_slice(&bp[..dir]);
    }
    if let Some(rp) = &r.path {
        if !rp.is_empty() {
            // :2112-2115 — with an authority and no base path the merged path must
            // start with '/'.
            if joined.is_empty() && (res.server.is_some() || res.port != 0) {
                joined.push(b'/');
            }
            joined.extend_from_slice(rp);
        }
    }
    normalize_uri_path(&mut joined);
    res.path = Some(joined);
    format!("{scheme}{}", save_relative_ref(Some(scheme), &res))
}

/// `xmlBuildURI` (uri.c:1903): resolve `reference` against `base`. `None` when the reference is no URI reference, or
/// when there is nothing to resolve.
///
/// A reference with a scheme comes back as it is, and `C:/x` has one. Every other answer is written out by
/// `xmlSaveUri`, so `a%2Fb` becomes `a/b`, but `a%20b` and `%E9` stay: a loader gets the name with its escapes.
/// A base that is no URI reference, such as one with a space or a backslash, is ignored (uri.c:1945-1951).
pub(crate) fn build_uri(reference: &str, base: Option<&str>) -> Option<String> {
    let base = base.filter(|base| uri_reference_is_valid(base));
    if reference.is_empty() {
        // The base itself, without its fragment (uri.c:1952-1961).
        return save_reference(base?.split('#').next().unwrap_or_default());
    }
    if !uri_reference_is_valid(reference) {
        return None;
    }
    if has_uri_scheme(reference) {
        return Some(reference.to_string());
    }
    match base {
        Some(base) => Some(merge_and_save(reference, base)),
        None => save_reference(reference),
    }
}

/// NUL-tolerant byte read — libxml2 reads past the end of its NUL-terminated
/// buffers, so out-of-range positions behave like a 0 byte.
pub(super) fn byte_at(b: &[u8], i: usize) -> u8 {
    if i < b.len() { b[i] } else { 0 }
}

/// ISA_PCHAR (uri.c:198): unreserved / pct-encoded / sub-delims / ':' / '@'.
pub(super) fn isa_pchar(b: &[u8], i: usize) -> bool {
    let c = byte_at(b, i);
    isa_unreserved(c) || isa_pct(b, i) || isa_sub_delim(c) || c == b':' || c == b'@'
}

/// ISA_PCT_ENCODED (uri.c:192): '%' followed by two hex digits.
pub(super) fn isa_pct(b: &[u8], i: usize) -> bool {
    byte_at(b, i) == b'%'
        && byte_at(b, i + 1).is_ascii_hexdigit()
        && byte_at(b, i + 2).is_ascii_hexdigit()
}

/// ISA_UNRESERVED (uri.c:185): ALPHA / DIGIT / '-' / '.' / '_' / '~'.
pub(super) fn isa_unreserved(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'~')
}

/// ISA_SUB_DELIM (uri.c:163).
pub(super) fn isa_sub_delim(c: u8) -> bool {
    matches!(
        c,
        b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'='
    )
}

/// xmlParse3986Segment (uri.c:563): `*pchar` without `forbid`; `empty` allows
/// a zero-length segment. None = failure (the cursor is left where libxml2
/// leaves `*str`). Note a `forbid` character as the FIRST byte still "succeeds"
/// with zero consumption (the ISA_PCHAR check passes, the while loop stops).
pub(super) fn parse3986_segment(
    b: &[u8],
    i: usize,
    forbid: Option<u8>,
    empty: bool,
) -> Option<usize> {
    if !isa_pchar(b, i) {
        return if empty { Some(i) } else { None };
    }
    let mut j = i;
    while isa_pchar(b, j) && Some(byte_at(b, j)) != forbid {
        j += 1;
    }
    Some(j)
}

/// xmlParse3986PathAbEmpty (uri.c:592): *( "/" segment ).
pub(super) fn parse3986_path_abempty(b: &[u8], mut i: usize) -> Option<usize> {
    while byte_at(b, i) == b'/' {
        i += 1;
        i = parse3986_segment(b, i, None, true)?;
    }
    Some(i)
}

/// xmlParse3986PathAbsolute (uri.c:632): "/" segment-nz *( "/" segment ). An
/// empty first segment skips the trailing loop but the production still
/// succeeds — leftover characters are rejected by the caller's end check.
pub(super) fn parse3986_path_absolute(b: &[u8], i: usize) -> Option<usize> {
    if byte_at(b, i) != b'/' {
        return None;
    }
    let mut j = i + 1;
    if let Some(k) = parse3986_segment(b, j, None, false) {
        j = k;
        while byte_at(b, j) == b'/' {
            j += 1;
            j = parse3986_segment(b, j, None, true)?;
        }
    }
    Some(j)
}

/// xmlParse3986PathRootless (uri.c:678): segment-nz *( "/" segment ).
pub(super) fn parse3986_path_rootless(b: &[u8], i: usize) -> Option<usize> {
    let mut j = parse3986_segment(b, i, None, false)?;
    while byte_at(b, j) == b'/' {
        j += 1;
        j = parse3986_segment(b, j, None, true)?;
    }
    Some(j)
}

/// xmlParse3986PathNoScheme (uri.c:720): segment-nz-nc *( "/" segment ) — the
/// first segment must not contain ':' (":foo" consumes nothing and is then
/// rejected by the caller's end check, uri.c:852).
pub(super) fn parse3986_path_no_scheme(b: &[u8], i: usize) -> Option<usize> {
    let mut j = parse3986_segment(b, i, Some(b':'), false)?;
    while byte_at(b, j) == b'/' {
        j += 1;
        j = parse3986_segment(b, j, None, true)?;
    }
    Some(j)
}

/// xmlParse3986DecOctet (uri.c:407): 1-3 digits within 0-255. libxml2's last
/// branch checks `*(cur+2) >= '0'` (not `<= '5'`) — "259" is accepted as a
/// dec-octet there; unobservable for accept/reject because the reg-name
/// fallback consumes the same characters (uri.c:489).
pub(super) fn parse3986_dec_octet(b: &[u8], i: usize) -> Option<usize> {
    if !byte_at(b, i).is_ascii_digit() {
        return None;
    }
    if !byte_at(b, i + 1).is_ascii_digit() {
        return Some(i + 1); // one digit
    }
    if byte_at(b, i) != b'0' && !byte_at(b, i + 2).is_ascii_digit() {
        return Some(i + 2); // 10-99
    }
    // 100-199 / 200-249 / 250-255 (uri.c:415-423). The last branch checks
    // `*(cur+2) >= '0'` instead of `<= '5'`, so even "259" is accepted there;
    // unobservable for accept/reject because the reg-name fallback
    // (uri.c:489) consumes the same characters.
    let three = byte_at(b, i + 2);
    let ok = (byte_at(b, i) == b'1' && three.is_ascii_digit())
        || (byte_at(b, i) == b'2'
            && ((b'0'..=b'4').contains(&byte_at(b, i + 1)) && three.is_ascii_digit()
                || (byte_at(b, i + 1) == b'5' && three >= b'0')));
    if ok { Some(i + 3) } else { None }
}

/// The end of a full IPv4 address (dec-octet '.' dec-octet '.' dec-octet '.'
/// dec-octet, uri.c:466-482) or None — the host then falls back to reg-name.
pub(super) fn ipv4_end(b: &[u8], i: usize) -> Option<usize> {
    let mut j = parse3986_dec_octet(b, i)?;
    if byte_at(b, j) != b'.' {
        return None;
    }
    j = parse3986_dec_octet(b, j + 1)?;
    if byte_at(b, j) != b'.' {
        return None;
    }
    j = parse3986_dec_octet(b, j + 1)?;
    if byte_at(b, j) != b'.' {
        return None;
    }
    parse3986_dec_octet(b, j + 1)
}

/// xmlParse3986Host (uri.c:445): IP-literal / IPv4 / reg-name. Only a '['
/// without a closing ']' fails; reg-name never fails (it may consume nothing).
pub(super) fn parse3986_host(b: &[u8], i: usize) -> Option<usize> {
    if byte_at(b, i) == b'[' {
        let mut j = i + 1;
        while j < b.len() && byte_at(b, j) != b']' {
            j += 1;
        }
        if j >= b.len() {
            return None;
        }
        return Some(j + 1);
    }
    if byte_at(b, i).is_ascii_digit() {
        if let Some(j) = ipv4_end(b, i) {
            return Some(j);
        }
        // not_ipv4: reg-name from the start (uri.c:483-484).
    }
    let mut j = i;
    while isa_unreserved(byte_at(b, j)) || isa_pct(b, j) || isa_sub_delim(byte_at(b, j)) {
        j += 1;
    }
    Some(j)
}

/// xmlParse3986Port (uri.c:331): *DIGIT with libxml2's INT_MAX overflow guard.
pub(super) fn parse3986_port(b: &[u8], i: usize) -> Option<usize> {
    if !byte_at(b, i).is_ascii_digit() {
        return None;
    }
    let mut j = i;
    let mut port: i64 = 0;
    while byte_at(b, j).is_ascii_digit() {
        let digit = (byte_at(b, j) - b'0') as i64;
        if port > i32::MAX as i64 / 10 {
            return None;
        }
        port *= 10;
        if port > i32::MAX as i64 - digit {
            return None;
        }
        port += digit;
        j += 1;
    }
    Some(j)
}

/// xmlParse3986Authority (uri.c:521): [ userinfo "@" ] host [ ":" port ]. A
/// userinfo run not terminated by '@' is discarded (uri.c:531-532).
pub(super) fn parse3986_authority(b: &[u8], i: usize) -> Option<usize> {
    authority_parts(b, i).map(|parts| parts.end)
}

/// xmlParse3986HierPart (uri.c:765): "//" authority path-abempty /
/// path-absolute / path-rootless / path-empty.
pub(super) fn parse3986_hier_part(b: &[u8], i: usize) -> Option<usize> {
    if byte_at(b, i) == b'/' && byte_at(b, i + 1) == b'/' {
        let j = parse3986_authority(b, i + 2)?;
        return parse3986_path_abempty(b, j);
    }
    if byte_at(b, i) == b'/' {
        return parse3986_path_absolute(b, i);
    }
    if isa_pchar(b, i) {
        return parse3986_path_rootless(b, i);
    }
    Some(i) // path-empty
}

/// xmlParse3986Query (uri.c:287): *( pchar / "/" / "?" ). No IS_UNWISE —
/// xmlParseURI's uri has cleanup == 0, so that branch is dead (uri.c:297).
pub(super) fn parse3986_query(b: &[u8], mut i: usize) -> usize {
    while isa_pchar(b, i) || byte_at(b, i) == b'/' || byte_at(b, i) == b'?' {
        i += 1;
    }
    i
}

/// xmlParse3986Fragment (uri.c:250): *( pchar / "/" / "?" / "[" / "]" ) — the
/// brackets are allowed for xpointer schemes (uri.c:242-246).
pub(super) fn parse3986_fragment(b: &[u8], mut i: usize) -> usize {
    while isa_pchar(b, i) || matches!(byte_at(b, i), b'/' | b'?' | b'[' | b']') {
        i += 1;
    }
    i
}

/// xmlParse3986URI (uri.c:873): scheme ":" hier-part [ "?" query ] [ "#"
/// fragment ], and the whole string must be consumed (:894).
pub(super) fn uri_absolute(b: &[u8]) -> Option<usize> {
    if !byte_at(b, 0).is_ascii_alphabetic() {
        return None;
    }
    let mut i = 1;
    while byte_at(b, i).is_ascii_alphabetic()
        || byte_at(b, i).is_ascii_digit()
        || matches!(byte_at(b, i), b'+' | b'-' | b'.')
    {
        i += 1;
    }
    if byte_at(b, i) != b':' {
        return None;
    }
    let mut i = parse3986_hier_part(b, i + 1)?;
    if byte_at(b, i) == b'?' {
        i = parse3986_query(b, i + 1);
    }
    if byte_at(b, i) == b'#' {
        i = parse3986_fragment(b, i + 1);
    }
    if i == b.len() { Some(i) } else { None }
}

/// xmlParse3986RelativeRef (uri.c:819): "//" authority path-abempty /
/// path-absolute / path-noscheme / path-empty, then query/fragment, and the
/// whole string must be consumed (:852).
pub(super) fn uri_relative(b: &[u8]) -> Option<usize> {
    let mut i = 0;
    if byte_at(b, i) == b'/' && byte_at(b, i + 1) == b'/' {
        i = parse3986_authority(b, i + 2)?;
        i = parse3986_path_abempty(b, i)?;
    } else if byte_at(b, i) == b'/' {
        i = parse3986_path_absolute(b, i)?;
    } else if isa_pchar(b, i) {
        i = parse3986_path_no_scheme(b, i)?;
    }
    if byte_at(b, i) == b'?' {
        i = parse3986_query(b, i + 1);
    }
    if byte_at(b, i) == b'#' {
        i = parse3986_fragment(b, i + 1);
    }
    if i == b.len() { Some(i) } else { None }
}

/// xmlNormalizeURIPath (uri-2.11.9.c:1430-1604) — the normalisation [`merge_and_save`]'s step 6
/// applies (uri.c:2133). Only `/` separates: a `\\` that a `%5C` stood for is part of a name.
pub(super) fn normalize_uri_path(path: &mut Vec<u8>) {
    // Pass 1 (:1436-1484) — the leading '/' run is skipped, so an all-'/' path
    // is left alone; then "./" segments, a trailing "." and runs of '/' go.
    let mut cur = 0usize;
    while byte_at(path, cur) == b'/' {
        cur += 1;
    }
    if byte_at(path, cur) == 0 {
        return;
    }
    let mut out = cur;
    'copy: loop {
        if byte_at(path, cur) == 0 {
            break;
        }
        if byte_at(path, cur) == b'.' && byte_at(path, cur + 1) == b'/' {
            cur += 2; // (c)
            while byte_at(path, cur) == b'/' {
                cur += 1;
            }
            continue;
        }
        if byte_at(path, cur) == b'.' && byte_at(path, cur + 1) == 0 {
            break; // (d) :1468-1469
        }
        loop {
            let c = byte_at(path, cur);
            if c == 0 {
                break 'copy; // done_cd
            }
            if c == b'/' {
                break;
            }
            path[out] = path[cur];
            out += 1;
            cur += 1;
        }
        while byte_at(path, cur) == b'/' && byte_at(path, cur + 1) == b'/' {
            cur += 1;
        }
        path[out] = path[cur];
        out += 1;
        cur += 1;
    }
    path.truncate(out);
    // Pass 2 (:1486-1577) — remove every "<segment>/.." pair, then back up to
    // the previous segment's head so "foo/bar/../.." loses BOTH.
    let mut cur = 0usize;
    while byte_at(path, cur) == b'/' {
        cur += 1;
    }
    if byte_at(path, cur) == 0 {
        return;
    }
    loop {
        let mut segp = cur;
        while byte_at(path, segp) != b'/' && byte_at(path, segp) != 0 {
            segp += 1;
        }
        if byte_at(path, segp) == 0 {
            break; // the last segment: two are needed (:1523-1527)
        }
        segp += 1; // the head of the segment behind that '/'
        // (:1529-1538) KEEP this segment when it is the ".." at the pair's head
        // or when the next one is not a complete ".." segment.
        let keep =
            (byte_at(path, cur) == b'.' && byte_at(path, cur + 1) == b'.' && segp == cur + 3)
                || (byte_at(path, segp) != b'.'
                    || byte_at(path, segp + 1) != b'.'
                    || (byte_at(path, segp + 2) != b'/' && byte_at(path, segp + 2) != 0));
        if keep {
            cur = segp;
            continue;
        }
        if byte_at(path, segp + 2) == 0 {
            path.truncate(cur); // (:1548-1551) the ".." is the last segment
            break;
        }
        // (:1552-1557) copy everything behind the ".." over this segment.
        let start = segp + 3;
        let tail: Vec<u8> = if start <= path.len() {
            path[start..].to_vec()
        } else {
            Vec::new()
        };
        path.truncate(cur);
        path.extend_from_slice(&tail);
        // (:1559-1575) back up over the previous '/' run; at the head there is
        // no previous segment, so the walk restarts here.
        let mut back = cur;
        while back > 0 && byte_at(path, back - 1) == b'/' {
            back -= 1;
        }
        if back == 0 {
            continue;
        }
        cur = back;
        while cur > 0 && byte_at(path, cur - 1) != b'/' {
            cur -= 1;
        }
    }
    // Step (g) (:1579-1602) — an ABSOLUTE path drops its leading ".." segments.
    if byte_at(path, 0) == b'/' {
        let mut c = 0usize;
        while byte_at(path, c) == b'/'
            && byte_at(path, c + 1) == b'.'
            && byte_at(path, c + 2) == b'.'
            && (byte_at(path, c + 3) == b'/' || byte_at(path, c + 3) == 0)
        {
            c += 3;
        }
        if c != 0 {
            let tail: Vec<u8> = if c <= path.len() {
                path[c..].to_vec()
            } else {
                Vec::new()
            };
            path.clear();
            path.extend_from_slice(&tail);
        }
    }
}

/// The four components [`xmlBuildRelativeURI`] compares out of
/// `xmlParseURIReference` (uri-2.11.9.c:2194-2195).
#[derive(Debug, PartialEq)]
pub(super) struct RefParts {
    /// `uri->scheme` — NULL for a relative reference (:2237).
    pub(super) scheme: Option<Vec<u8>>,
    /// `uri->server` — NULL when the host region is empty (relative.c:495-500).
    pub(super) server: Option<Vec<u8>>,
    /// `uri->port`; PORT_EMPTY (0) when there is none.
    pub(super) port: i64,
    /// `uri->path` — NULL when the path region is empty (:843-847).
    pub(super) path: Option<Vec<u8>>,
}

/// xmlParse3986URIReference (uri-2.11.9.c:913-935): the ABSOLUTE production is
/// tried first and the RELATIVE one only when it fails. `None` is the error
/// answer :2211-2212 / :2228-2229 turn into a NULL return.
///
/// The query and the fragment are NOT carried: [`build_relative_uri`] never
/// reads them, and both inputs here come out of [`build_uri`] (no fragment) or
/// out of an `xml:base` attribute.
pub(super) fn ref_parts(b: &[u8]) -> Option<RefParts> {
    if byte_at(b, 0).is_ascii_alphabetic() {
        let mut i = 1;
        while byte_at(b, i).is_ascii_alphabetic()
            || byte_at(b, i).is_ascii_digit()
            || matches!(byte_at(b, i), b'+' | b'-' | b'.')
        {
            i += 1;
        }
        if byte_at(b, i) == b':' {
            // xmlParse3986HierPart (uri-2.11.9.c:765-800).
            let start = i + 1;
            let mut server = None;
            let mut port = 0i64;
            let mut j = start;
            if byte_at(b, j) == b'/' && byte_at(b, j + 1) == b'/' {
                let auth = authority_parts(b, j + 2)?;
                j = auth.end;
                let host = unescape_bytes(&b[auth.host.0..auth.host.1]);
                server = (!host.is_empty()).then_some(host);
                port = auth.port.map(|(s, e)| port_value(&b[s..e])).unwrap_or(0);
                j = parse3986_path_abempty(b, j)?;
            } else if byte_at(b, j) == b'/' {
                j = parse3986_path_absolute(b, j)?;
            } else if isa_pchar(b, j) {
                j = parse3986_path_rootless(b, j)?;
            }
            return Some(RefParts {
                scheme: Some(b[..i].to_vec()),
                server,
                port,
                path: (j > start).then(|| unescape_bytes(&b[start..j])),
            });
        }
    }
    parse_relative_ref(b).map(|r| RefParts {
        scheme: None,
        server: r.server,
        port: r.port,
        path: r.path,
    })
}

/// xmlBuildRelativeURI (uri-2.11.9.c:2187-2376) — express `uri` relative to
/// `base`. The XInclude `xml:base` fixup
/// (xinclude-2.11.9.c:1557) is its ONLY caller in the tree we port.
///
/// `None` is the C's NULL: an EMPTY URI (:2199-2200) or a reference that does
/// not parse (:2211-2212, :2228-2229). The xinclude caller turns that into the
/// recorded "trying to build relative URI" error (:1558-1560), which this code
/// tracks as error TEXT.
///
/// Two simplifications, both unobservable here:
/// * a reference whose first character is '.' keeps its PATH verbatim
///   (:2209-2214, :2226-2231) — no scheme, server or port is parsed for it;
/// * the path is NOT re-normalised. Both inputs already come out of
///   [`build_uri`] (or out an `xml:base` attribute that [`build_uri`] merged),
///   and 2.11.9's `xmlParseURIReference` does not normalise either.
pub(crate) fn build_relative_uri(uri: &str, base: Option<&str>) -> Option<String> {
    if uri.is_empty() {
        return None; // :2199-2200
    }
    let b = uri.as_bytes();
    let reference = if b.first() == Some(&b'.') {
        RefParts {
            scheme: None,
            server: None,
            port: 0,
            path: Some(b.to_vec()),
        }
    } else {
        ref_parts(b)?
    };
    // :2219-2222 — a NULL or EMPTY base returns the URI unchanged.
    let base = base.filter(|s| !s.is_empty());
    let Some(base) = base else {
        return Some(uri.to_string());
    };
    let bb = base.as_bytes();
    let bas = if bb.first() == Some(&b'.') {
        RefParts {
            scheme: None,
            server: None,
            port: 0,
            path: Some(bb.to_vec()),
        }
    } else {
        ref_parts(bb)?
    };
    // :2237-2244 — a URI WITH a scheme whose base carries a different one,
    // server or port is returned VERBATIM.
    if reference.scheme.is_some()
        && (bas.scheme.is_none()
            || bas.scheme != reference.scheme
            || bas.server != reference.server
            || bas.port != reference.port)
    {
        return Some(uri.to_string());
    }
    // :2245-2248 — equal paths give the EMPTY string (two NULLs are equal).
    if bas.path == reference.path {
        return Some(String::new());
    }
    // :2249-2252 — a base with NO path: the reference's path stands alone,
    // RAW (2.11.9 jumps straight to `done`; the 2.16 rewrite escapes it).
    if bas.path.is_none() {
        let raw = reference.path.as_deref().unwrap_or(b"");
        return Some(String::from_utf8_lossy(raw).into_owned());
    }
    // :2253-2256 — a reference with NO path is compared as "/".
    let rptr_in: &[u8] = reference.path.as_deref().unwrap_or(b"/");
    let bptr_in: &[u8] = bas.path.as_deref().unwrap_or(b"");
    let mut rptr: &[u8] = rptr_in;
    if rptr.starts_with(b"./") {
        rptr = &rptr[2..]; // :2272-2273
    }
    let mut bptr: &[u8] = bptr_in;
    if bptr.starts_with(b"./") {
        bptr = &bptr[2..]; // :2274-2275
    } else if bptr.first() == Some(&b'/') && rptr.first() != Some(&b'/') {
        bptr = &bptr[1..]; // :2276-2277
    }
    // :2278-2284 — the first position where the two paths differ; past the end
    // both read the NUL, which compares EQUAL.
    let pos = (0..).take_while(|&i| bptr.get(i) == rptr.get(i)).count();
    if bptr.get(pos) == rptr.get(pos) {
        return Some(String::new());
    }
    // :2290-2295 — back up in the REFERENCE to the last '/', the start of its
    // unique suffix.
    let mut ix = pos;
    while ix > 0 && rptr[ix - 1] != b'/' {
        ix -= 1;
    }
    let uptr = &rptr[ix..];
    // :2300-2303 — count the '/' the BASE still has from that point.
    let mut nbslash = 0usize;
    for &c in &bptr[ix..] {
        if c == b'/' {
            nbslash += 1;
        }
    }
    // :2308-2311 — "foo/" against "foo/bar" is "./".
    if nbslash == 0 && uptr.is_empty() {
        return Some("./".to_string());
    }
    // :2316-2321 — no '/' to climb: the unique suffix, escaped.
    if nbslash == 0 {
        return Some(escape_rel(uptr));
    }
    // :2337-2356 — as many "../" as needed, then the suffix. The leading '/' of
    // the suffix is DROPPED when a "../" was just written (:2346-2349).
    let mut out: Vec<u8> = Vec::with_capacity(3 * nbslash + uptr.len());
    for _ in 0..nbslash {
        out.extend_from_slice(b"../");
    }
    if !uptr.is_empty() {
        if uptr[0] == b'/' {
            out.extend_from_slice(&uptr[1..]);
        } else {
            out.extend_from_slice(uptr);
        }
    }
    Some(escape_rel(&out))
}

/// The escape :2319 / :2361 apply — `xmlURIEscapeStr(val, "/;&=+$,")`.
pub(super) fn escape_rel(bytes: &[u8]) -> String {
    uri_escape_str(&String::from_utf8_lossy(bytes), "/;&=+$,")
}

/// Split a URI reference into the part WITHOUT its fragment and the fragment
/// itself. `document()` does this with `xmlParseURI` + `xmlSaveUri`
/// (functions.c:296-312): the fragment is whatever follows the first `#`, and
/// the URI handed to the loader is the re-serialised remainder.
///
/// A reference with no `#` is returned unchanged with `None`. libxslt writes the
/// other ones out again, for which there is [`save_reference`].
///
/// The pieces come back still ESCAPED: libxml2 unescapes them while parsing
/// (`xmlParse3986Fragment`:281) and `xmlResolvePath` (:1898) unescapes the
/// reference again before resolving, so `doc%5Ffile.xml` reaches the loader as
/// `doc_file.xml` and `%7C` reaches an XPointer body as a real `|`
/// (`third_party/libxslt/tests/documents/test.xml`). The caller applies
/// [`uri_unescape`] to both pieces; libxslt ends up unescaping twice in the
/// path case (parse → `xmlSaveUri` re-escape → `xmlResolvePath` unescape),
/// which is a no-op round trip for every character `xmlSaveUri` escapes.
///
/// The caller has checked the reference with [`uri_reference_is_valid`].
pub(crate) fn split_uri_fragment(uri: &str) -> (String, Option<String>) {
    match uri.find('#') {
        Some(i) => (uri[..i].to_string(), Some(uri[i + 1..].to_string())),
        None => (uri.to_string(), None),
    }
}

/// Resolve a system id against a base with the XML_MAX_URI_LENGTH checks of
/// xmlSAX2ResolveEntity (SAX2.c:417-435): systemId, base and the resolved URI
/// are each capped at 2000 bytes (RESOURCE_LIMIT fatals).
pub(super) fn resolve_uri(system_id: &str, base: Option<&str>) -> Result<String, Error> {
    if system_id.len() > MAX_URI_LENGTH || base.is_some_and(|b| b.len() > MAX_URI_LENGTH) {
        return Err(xml("RESOURCE_LIMIT: URI too long"));
    }
    let Some(uri) = build_uri(system_id, base) else {
        return Err(xml("INVALID_URI"));
    };
    if uri.len() > MAX_URI_LENGTH {
        return Err(xml("RESOURCE_LIMIT: URI too long"));
    }
    Ok(uri)
}
