//! Character classes of XML 1.0 and checks of names and tokens (chvalid.c, valid.c).

use super::*;

// ---------------------------------------------------------------------------
// Character classes (libxml2 include/libxml/chvalid.h, parser.c:2984-3073)
// ---------------------------------------------------------------------------

/// XML 1.0 5th-edition NameStartChar (the "New" tables libxml2 uses; xsltproc
/// never sets XML_PARSE_OLD10). Note the 0xEFFFF cap and the ' ', '>', '/'
/// accelerators that can never be name characters. `pub(crate)`: the
/// `xsltGetQNameURI`/`xmlValidateNCName` port in [`crate::templates`] needs
/// the same classes.
pub(crate) fn is_name_start(c: char) -> bool {
    if c == ' ' || c == '>' || c == '/' {
        return false;
    }
    let u = u32::from(c);
    (u >= 'a' as u32 && u <= 'z' as u32)
        || (u >= 'A' as u32 && u <= 'Z' as u32)
        || u == '_' as u32
        || u == ':' as u32
        || (0xC0..=0xD6).contains(&u)
        || (0xD8..=0xF6).contains(&u)
        || (0xF8..=0x2FF).contains(&u)
        || (0x370..=0x37D).contains(&u)
        || (0x37F..=0x1FFF).contains(&u)
        || (0x200C..=0x200D).contains(&u)
        || (0x2070..=0x218F).contains(&u)
        || (0x2C00..=0x2FEF).contains(&u)
        || (0x3001..=0xD7FF).contains(&u)
        || (0xF900..=0xFDCF).contains(&u)
        || (0xFDF0..=0xFFFD).contains(&u)
        || (0x10000..=0xEFFFF).contains(&u)
}

/// NameChar = NameStartChar + digits, '-', '.', 0xB7, 0x300-0x36F, 0x203F-0x2040.
pub(crate) fn is_name_char(c: char) -> bool {
    if c == ' ' || c == '>' || c == '/' {
        return false;
    }
    let u = u32::from(c);
    (u >= 'a' as u32 && u <= 'z' as u32)
        || (u >= 'A' as u32 && u <= 'Z' as u32)
        || (u >= '0' as u32 && u <= '9' as u32)
        || u == '_' as u32
        || u == ':' as u32
        || u == '-' as u32
        || u == '.' as u32
        || u == 0xB7
        || (0xC0..=0xD6).contains(&u)
        || (0xD8..=0xF6).contains(&u)
        || (0xF8..=0x2FF).contains(&u)
        || (0x300..=0x36F).contains(&u)
        || (0x370..=0x37D).contains(&u)
        || (0x37F..=0x1FFF).contains(&u)
        || (0x200C..=0x200D).contains(&u)
        || (0x203F..=0x2040).contains(&u)
        || (0x2070..=0x218F).contains(&u)
        || (0x2C00..=0x2FEF).contains(&u)
        || (0x3001..=0xD7FF).contains(&u)
        || (0xF900..=0xFDCF).contains(&u)
        || (0xFDF0..=0xFFFD).contains(&u)
        || (0x10000..=0xEFFFF).contains(&u)
}

/// NCName start/continuation for libxml2's XPath scanner: `xmlXPathParseNCName`
/// (xpath-2.11.9.c:9748) rejects ':' as a first AND a continuation character
/// (the complex path's `(!qualified) || (c != ':')` clauses), and accepts
/// everything else [`is_name_start`]/[`is_name_char`] do — including 0xB7,
/// which chvalid.h classifies as an Extender (`xmlIsExtender_ch`, chvalid.h:153).
/// `pub(crate)`: [`crate::xpointer`]'s `xmlns()` scheme scans an NCName.
pub(crate) fn is_ncname_start(c: char) -> bool {
    is_name_start(c) && c != ':'
}

pub(crate) fn is_ncname_char(c: char) -> bool {
    is_name_char(c) && c != ':'
}

/// IS_CHAR (xmlIsCharQ, chvalid.h:117): the characters legal anywhere in a
/// document. Lenient about 0x7F-0x9F and most noncharacters, strict about
/// control characters, surrogates and 0xFFFE/0xFFFF. Also used by the
/// serializer's attribute hex-charref branch (crate/safexslt/src/serialize.rs).
pub(crate) fn is_char(c: u32) -> bool {
    if c < 0x100 {
        (0x09..=0x0A).contains(&c) || c == 0x0D || c >= 0x20
    } else {
        (0x100..=0xD7FF).contains(&c)
            || (0xE000..=0xFFFD).contains(&c)
            || (0x10000..=0x10FFFF).contains(&c)
    }
}

/// PubidChar (xmlIsPubidChar_tab, codegen/ranges.inc): the characters legal
/// inside a Public Identifier literal. Deliberately excludes '"', '&', '<',
/// '>', '[', '\\', ']', '^', '`', '{', '|', '}'.
pub(crate) fn is_pubid_char(c: char) -> bool {
    matches!(
        c as u32,
        0x0A | 0x0D | 0x20 | 0x21 | 0x23..=0x25 | 0x27..=0x2F | 0x30..=0x39 | 0x3A | 0x3B | 0x3D
            | 0x3F | 0x40 | 0x41..=0x5A | 0x5F | 0x61..=0x7A
    )
}

/// IS_BLANK (xmlIsBlank_ch): space, tab, LF, CR.
pub(super) fn is_blank(c: char) -> bool {
    c == ' ' || (0x09..=0x0A).contains(&(c as u32)) || c == '\r'
}

/// IS_BYTE_CHAR (xmlIsChar_ch, chvalid.h:108): tab, LF, CR and anything >= 0x20.
pub(crate) fn is_byte_char(c: char) -> bool {
    let u = c as u32;
    (0x09..=0x0A).contains(&u) || u == 0x0D || u >= 0x20
}

pub(super) fn is_blank_byte(b: u8) -> bool {
    b == b' ' || (0x09..=0x0A).contains(&b) || b == b'\r'
}

/// xmlSplitQName3 (tree.c:268): split a name stored in the DTD at its FIRST
/// ':'. A name starting with ':' ("nasty but valid", tree.c:275) or ending
/// with ':' is not split — the whole name is the local part with no prefix.
/// Used for DTD element/attribute names, which are never namespace-resolved
/// (xmlAddDefAttrs, parser.c:1084/1138). Returns `(local, prefix)`.
pub(super) fn split_qname3(name: &str) -> (String, Option<String>) {
    if name.starts_with(':') {
        return (name.to_string(), None);
    }
    let Some(i) = name.find(':') else {
        return (name.to_string(), None);
    };
    // A trailing ':' is not a split (tree.c:285: `name[l+1] == 0`). ':' is
    // ASCII, so byte indices are char boundaries.
    if i + 1 >= name.len() {
        return (name.to_string(), None);
    }
    (name[i + 1..].to_string(), Some(name[..i].to_string()))
}

/// xmlValidateAttributeValueInternal (valid.c:3872-3892): the check
/// xmlAddAttributeDecl runs on every literal default BEFORE storing it
/// (valid.c:2020-2028). CDATA is unchecked; the other types
/// are character productions. The C's `doc` argument only matters for
/// documents parsed with XML_PARSE_OLD10 — xsltproc never sets it, so the
/// new productions apply and [`is_name_start`]/[`is_name_char`] are exactly
/// the char sets xmlIsDocNameStartChar/xmlIsDocNameChar use (valid.c:3525/3555).
pub(super) fn attr_default_valid(atype: &AttrType, value: &str) -> bool {
    match atype {
        AttrType::CData => true,
        AttrType::Id | AttrType::IdRef | AttrType::Entity | AttrType::Notation(_) => {
            validate_name_value(value)
        }
        AttrType::IdRefs | AttrType::Entities => validate_names_value(value),
        AttrType::Nmtoken => validate_nmtoken_value(value),
        AttrType::Nmtokens | AttrType::Enumerated(_) => validate_nmtokens_value(value),
    }
}

/// xmlValidateNameValueInternal (valid.c:3603-3624): the Name production —
/// a NameStartChar first, NameChars after, nothing else (an empty value
/// fails: the C reads val 0 and NameStart(0) is false).
pub(super) fn validate_name_value(v: &str) -> bool {
    let mut chars = v.chars();
    match chars.next() {
        Some(c) if is_name_start(c) => {}
        _ => return false,
    }
    chars.all(is_name_char)
}

/// xmlValidateNamesValueInternal (valid.c:3651-3692): Names — Name-separated
/// by 0x20 ONLY (erratum E20: the C does not test IS_BLANK here), and a
/// trailing run of 0x20 fails (val 0 hits the NameStart test).
pub(super) fn validate_names_value(v: &str) -> bool {
    let mut chars = v.chars().peekable();
    if !matches!(chars.peek(), Some(&c) if is_name_start(c)) {
        return false;
    }
    chars.next();
    while matches!(chars.peek(), Some(&c) if is_name_char(c)) {
        chars.next();
    }
    while chars.peek() == Some(&' ') {
        while chars.peek() == Some(&' ') {
            chars.next();
        }
        if !matches!(chars.peek(), Some(&c) if is_name_start(c)) {
            return false;
        }
        chars.next();
        while matches!(chars.peek(), Some(&c) if is_name_char(c)) {
            chars.next();
        }
    }
    chars.peek().is_none()
}

/// xmlValidateNmtokenValueInternal (valid.c:3721-3743): the Nmtoken
/// production — the FIRST char may be a NameChar (digits, '-', '.', 0xB7,
/// ...), not only a NameStartChar.
pub(super) fn validate_nmtoken_value(v: &str) -> bool {
    let mut chars = v.chars();
    match chars.next() {
        Some(c) if is_name_char(c) => {}
        _ => return false,
    }
    chars.all(is_name_char)
}

/// xmlValidateNmtokensValueInternal (valid.c:3774-3819): Nmtokens — leading
/// IS_BLANK (space, tab, CR, LF) is skipped, tokens are 0x20-separated, and
/// a trailing run of 0x20 ends the value with 1 (the `if (val == 0)
/// return(1)` arm at :3802).
pub(super) fn validate_nmtokens_value(v: &str) -> bool {
    let mut chars = v.chars().peekable();
    while matches!(chars.peek(), Some(&c) if c == ' ' || c == '\t' || c == '\r' || c == '\n') {
        chars.next();
    }
    if !matches!(chars.peek(), Some(&c) if is_name_char(c)) {
        return false;
    }
    while matches!(chars.peek(), Some(&c) if is_name_char(c)) {
        chars.next();
    }
    while chars.peek() == Some(&' ') {
        while chars.peek() == Some(&' ') {
            chars.next();
        }
        if chars.peek().is_none() {
            return true;
        }
        if !matches!(chars.peek(), Some(&c) if is_name_char(c)) {
            return false;
        }
        chars.next();
        while matches!(chars.peek(), Some(&c) if is_name_char(c)) {
            chars.next();
        }
    }
    chars.peek().is_none()
}
