//! SGML catalogs: reading and looking up (catalog.c).

use super::*;

/// catalog.c:2149-2159 — `xmlParseSGMLCatalogComment`. The caller only enters
/// here on `--` (the C's first guard is dead). An UNTERMINATED comment answers
/// None, and the caller's break then fails the WHOLE catalog (cur == NULL).
pub(super) fn parse_sgml_catalog_comment(content: &[u8], i: usize) -> Option<usize> {
    let mut j = i + 2;
    while byte_at(content, j) != 0
        && !(byte_at(content, j) == b'-' && byte_at(content, j + 1) == b'-')
    {
        j += 1;
    }
    if byte_at(content, j) == 0 {
        None
    } else {
        Some(j + 2)
    }
}

/// catalog.c:2171-2226 — `xmlParseSGMLCatalogPubid`. A quoted id consumes its
/// closing quote; an UNQUOTED one must END at a blank — at EOF the C's
/// IS_BLANK_CH(0) is false, so `SYSTEM foo bar` with no trailing blank FAILS.
/// An empty id is VALID (`Some("")`); a missing closing quote is None.
pub(super) fn parse_sgml_catalog_pubid(content: &[u8], i: usize) -> Option<(usize, String)> {
    let mut i = i;
    let stop = match byte_at(content, i) {
        b'"' => {
            i += 1;
            b'"'
        }
        b'\'' => {
            i += 1;
            b'\''
        }
        _ => b' ',
    };
    let mut buf: Vec<u8> = Vec::new();
    // :2193 — the `|| *cur == '?'` is redundant ('?' IS a pubid char, the
    // table verified above) but is kept as written.
    while is_pubid_byte(byte_at(content, i)) || byte_at(content, i) == b'?' {
        if byte_at(content, i) == stop && stop != b' ' {
            break;
        }
        if stop == b' ' && is_blank_byte(byte_at(content, i)) {
            break;
        }
        buf.push(byte_at(content, i));
        i += 1;
    }
    if stop == b' ' {
        if !is_blank_byte(byte_at(content, i)) {
            return None;
        }
    } else if byte_at(content, i) != stop {
        return None;
    } else {
        i += 1;
    }
    Some((i, String::from_utf8_lossy(&buf).into_owned()))
}

/// catalog.c:2238-2264 — `xmlParseSGMLCatalogName`. The first byte must be
/// IS_LETTER, '_' or ':'; then letters/digits/`.`/`-`/`_`/`:`, capped at
/// XML_MAX_NAMELEN = 100 (parserInternals.h:88) — a 100-char name returns
/// None. Bytes >= 0x80 count as letters through the Latin-1 base-char table,
/// so a UTF-8 catalog's continuation bytes can start a name.
pub(super) fn parse_sgml_catalog_name(content: &[u8], i: usize) -> Option<(usize, String)> {
    let mut i = i;
    let mut c = byte_at(content, i);
    if !(is_letter_byte(c) || c == b'_' || c == b':') {
        return None;
    }
    let mut buf: Vec<u8> = Vec::new();
    while is_letter_byte(c) || is_digit_byte(c) || c == b'.' || c == b'-' || c == b'_' || c == b':'
    {
        buf.push(c);
        i += 1;
        c = byte_at(content, i);
        if buf.len() >= 100 {
            return None;
        }
    }
    Some((i, String::from_utf8_lossy(&buf).into_owned()))
}

/// catalog.c:2316-2520 — `xmlParseSGMLCatalog`. The `super` parameter is
/// DROPPED: only `xmlLoadSGMLSuperCatalog` (:2635, xmlcatalog-CLI-only) passes
/// 1; xsltproc's road always expands CATALOG entries.
///
/// The C's error taxonomy, kept exactly:
/// * a scanner returning NULL (cur == NULL) ends the loop with -1 — the WHOLE
///   load fails;
/// * the keyword's missing blank (:2346-2350) `break`s the WHILE: the load
///   SUCCEEDS with everything from there unparsed;
/// * a missing blank INSIDE the switch (:2401/:2435) `break`s only the switch —
///   the trailing chain still runs (with sysid NULL → nothing stored) and the
///   loop CONTINUES at the offending byte;
/// * an UNKNOWN keyword is skipped whole (:2456 default), so its quoted
///   argument is then parsed as a keyword and fails the load;
/// * DELEGATE/ENTITY/DOCTYPE/LINKTYPE/NOTATION/SGMLDECL/DOCUMENT entries are
///   syntax-checked and dropped; CATALOG recurses (its own failure IGNORED,
///   :2501); BASE replaces the base with the RAW argument (:2465-2468).
///
/// Entries parsed before a mid-file failure STAY in the hash (C mutates the
/// same catalog on the way to -1).
pub(super) fn parse_sgml_catalog(catal: &mut Catalog, content: &[u8], file: &str) -> bool {
    let mut cur: Option<usize> = Some(0);
    let mut base = file.to_string();
    while let Some(i0) = cur {
        if byte_at(content, i0) == 0 {
            break;
        }
        let mut i = i0;
        skip_blanks(content, &mut i);
        if byte_at(content, i) == 0 {
            break;
        }
        if byte_at(content, i) == b'-' && byte_at(content, i + 1) == b'-' {
            cur = parse_sgml_catalog_comment(content, i);
            if cur.is_none() {
                break;
            }
            continue;
        }
        let mut sysid: Option<String> = None;
        let mut name;
        let mut entry_type = CatalogEntryType::None;
        match parse_sgml_catalog_name(content, i) {
            Some((next, n)) => {
                i = next;
                name = Some(n);
            }
            None => {
                cur = None;
                break;
            }
        }
        if !is_blank_byte(byte_at(content, i)) {
            // :2346-2350 — exits the WHILE; cur != NULL → the load SUCCEEDS.
            break;
        }
        skip_blanks(content, &mut i);
        let keyword = name.take().unwrap_or_default();
        if keyword == "SYSTEM" {
            entry_type = CatalogEntryType::SgmlSystem;
        } else if keyword == "PUBLIC" {
            entry_type = CatalogEntryType::SgmlPublic;
        } else if keyword == "DELEGATE" {
            entry_type = CatalogEntryType::SgmlDelegate;
        } else if keyword == "ENTITY" {
            entry_type = CatalogEntryType::SgmlEntity;
        } else if keyword == "DOCTYPE" {
            entry_type = CatalogEntryType::SgmlDoctype;
        } else if keyword == "LINKTYPE" {
            entry_type = CatalogEntryType::SgmlLinktype;
        } else if keyword == "NOTATION" {
            entry_type = CatalogEntryType::SgmlNotation;
        } else if keyword == "SGMLDECL" {
            entry_type = CatalogEntryType::SgmlSgmldecl;
        } else if keyword == "DOCUMENT" {
            entry_type = CatalogEntryType::SgmlDocument;
        } else if keyword == "CATALOG" {
            entry_type = CatalogEntryType::SgmlCatalog;
        } else if keyword == "BASE" {
            entry_type = CatalogEntryType::SgmlBase;
        } else if keyword == "OVERRIDE" {
            // :2374-2383 — the second name is parsed and DROPPED.
            match parse_sgml_catalog_name(content, i) {
                Some((next, _)) => cur = Some(next),
                None => {
                    cur = None;
                    break;
                }
            }
            continue;
        }
        // :2387-2458 — the switch. A `break` inside it exits the SWITCH; only
        // `cur == NULL` (set below) ends the loop.
        match entry_type {
            CatalogEntryType::SgmlEntity
            | CatalogEntryType::SgmlDoctype
            | CatalogEntryType::SgmlLinktype
            | CatalogEntryType::SgmlNotation => {
                if entry_type == CatalogEntryType::SgmlEntity && byte_at(content, i) == b'%' {
                    // :2389-2390 — the '%' is NOT consumed, so the name parse
                    // below FAILS on it: `ENTITY %pe "f"` fails the load.
                    entry_type = CatalogEntryType::SgmlPentity;
                }
                match parse_sgml_catalog_name(content, i) {
                    Some((next, n)) => {
                        i = next;
                        name = Some(n);
                        if is_blank_byte(byte_at(content, i)) {
                            skip_blanks(content, &mut i);
                            match parse_sgml_catalog_pubid(content, i) {
                                Some((next2, s)) => {
                                    i = next2;
                                    sysid = Some(s);
                                }
                                None => cur = None,
                            }
                        }
                    }
                    None => cur = None,
                }
            }
            CatalogEntryType::SgmlPublic
            | CatalogEntryType::SgmlSystem
            | CatalogEntryType::SgmlDelegate => {
                match parse_sgml_catalog_pubid(content, i) {
                    Some((next, n)) => {
                        i = next;
                        name = Some(n);
                        if entry_type != CatalogEntryType::SgmlSystem {
                            // :2420-2434 — normalize; an EMPTY result is a
                            // NULL name (the hash add then fails → dropped).
                            if let Some(n) = name.take() {
                                name = match normalize_public(&n) {
                                    None => Some(n),
                                    Some(s) if s.is_empty() => None,
                                    Some(s) => Some(s),
                                };
                            }
                        }
                        if is_blank_byte(byte_at(content, i)) {
                            skip_blanks(content, &mut i);
                            match parse_sgml_catalog_pubid(content, i) {
                                Some((next2, s)) => {
                                    i = next2;
                                    sysid = Some(s);
                                }
                                None => cur = None,
                            }
                        }
                    }
                    None => cur = None,
                }
            }
            CatalogEntryType::SgmlBase
            | CatalogEntryType::SgmlCatalog
            | CatalogEntryType::SgmlDocument
            | CatalogEntryType::SgmlSgmldecl => match parse_sgml_catalog_pubid(content, i) {
                Some((next, s)) => {
                    i = next;
                    sysid = Some(s);
                }
                None => cur = None,
            },
            _ => {}
        }
        // :2459-2512 — the trailing chain.
        if cur.is_none() {
            break;
        }
        match entry_type {
            CatalogEntryType::SgmlBase => {
                if let Some(s) = sysid {
                    base = s;
                }
            }
            CatalogEntryType::SgmlPublic | CatalogEntryType::SgmlSystem => {
                if let (Some(key), Some(sys)) = (name, sysid) {
                    // :2471-2484 — `xmlBuildURI(sysid, base)`, then the entry
                    // is BUILT and handed to the hash add; a duplicate name
                    // makes the add fail (-1) and C frees the new entry
                    // (:2480-2482) → the FIRST wins. A NULL name (empty
                    // normalized PUBLIC) fails the add the same way.
                    let filename = build_uri(&sys, Some(&base));
                    // :2477-2478 — the SGML entries carry PREFER_NONE.
                    let entry = new_catalog_entry(
                        entry_type,
                        Some(key.clone()),
                        filename.clone(),
                        None,
                        CatalogPrefer::None,
                    );
                    catal.sgml.entry(key).or_insert(entry);
                }
            }
            CatalogEntryType::SgmlCatalog => {
                if let Some(sys) = sysid {
                    let filename = build_uri(&sys, Some(&base));
                    // :2501 — the sub-catalog's own failure is IGNORED.
                    if let Some(filename) = filename {
                        expand_catalog(catal, &filename);
                    }
                }
            }
            _ => {}
        }
        cur = Some(i);
    }
    cur.is_some()
}

// ---------------------------------------------------------------------------
// The RESOLVE side: the SGML catalog lookups.
// ---------------------------------------------------------------------------

/// 2.11.9 catalog.c:2538-2563 — `xmlCatalogGetSGMLPublic`.
///
/// Three things the C does that a naive port would miss:
/// * the lookup NORMALIZES the public id first (:2545-2547) — [`normalize_public`]
///   answering `None` means the id is ALREADY normalized and stands as given;
/// * an EMPTY normalized result becomes a NULL key (:2547 `*normid != 0`), and
///   `xmlHashLookup3` answers NULL for a NULL key (2.11.9 hash.c:828-829) — so an
///   all-blank public id (`""`, `"   "`) resolves to NOTHING rather than to the
///   empty key `SYSTEM ""` can hold;
/// * a found entry is returned ONLY when its type is SGML_CATA_PUBLIC
///   (:2555-2558). The hash is first-wins, so a key can hold just one type; the
///   type check is what makes a SYSTEM entry invisible to the public road.
///
/// The C's `catal == NULL` guard (:2542-2543) has no counterpart: the Rust hash
/// always exists, and an EMPTY hash looks up nothing exactly like a NULL one.
pub fn get_sgml_public<'a>(catal: &'a Catalog, pubid: &str) -> Option<&'a str> {
    let norm = normalize_public(pubid);
    let key: Option<&str> = match norm.as_deref() {
        None => Some(pubid),
        Some("") => None,
        Some(s) => Some(s),
    };
    let entry = key.and_then(|k| catal.sgml.get(k))?;
    if entry.entry_type == CatalogEntryType::SgmlPublic {
        return entry.url.as_deref();
    }
    None
}

/// 2.11.9 catalog.c:2574-2587 — `xmlCatalogGetSGMLSystem`. The mirror of the
/// public lookup with NO normalization (:2581 is a plain `xmlHashLookup`) and the
/// SGML_CATA_SYSTEM type check (:2584-2585): a PUBLIC entry under the same key is
/// invisible here.
pub fn get_sgml_system<'a>(catal: &'a Catalog, sysid: &str) -> Option<&'a str> {
    let entry = catal.sgml.get(sysid)?;
    if entry.entry_type == CatalogEntryType::SgmlSystem {
        return entry.url.as_deref();
    }
    None
}

/// 2.11.9 catalog.c:2599-2616 — `xmlCatalogSGMLResolve`: PUBLIC first, SYSTEM only
/// when the public lookup MISSES (:2607-2614 — `ret != NULL` returns immediately).
/// The C's `catal->sgml == NULL` guard (:2604-2605) is again the empty-hash case.
///
/// The catalog TYPE is NOT checked here (the C doesn't either): the dispatch lives
/// in `xmlACatalogResolve*`, so an XML catalog reaching this
/// function simply finds its (empty) SGML hash and answers None.
pub fn sgml_resolve<'a>(
    catal: &'a Catalog,
    pubid: Option<&str>,
    sysid: Option<&str>,
) -> Option<&'a str> {
    pubid
        .and_then(|p| get_sgml_public(catal, p))
        .or_else(|| sysid.and_then(|s| get_sgml_system(catal, s)))
}
