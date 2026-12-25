//! Tests: the messages about text that is not well-formed. The expected rows are what the real
//! xsltproc printed for the same document.

use super::*;

/// Parse and return every message with its line, in order, without the source rows.
fn messages(text: &str) -> Vec<String> {
    use std::sync::{Arc, Mutex};
    let seen = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&seen);
    let sink = crate::runtime::install_bare_sink(Some(Arc::new(move |line| {
        if let crate::runtime::BareLine::Parser(e) = line {
            let first = e.message.trim_end_matches('\n').replace('\n', "|");
            let row = format!("{}:{} {first}", e.line, e.context[1].len());
            into.lock().unwrap().push(row);
        }
    })));
    let _ = parse(text.as_bytes());
    crate::runtime::install_bare_sink(sink);
    let rows = seen.lock().unwrap();
    rows.clone()
}

#[test]
fn every_mistake_is_reported_where_libxml2_reports_it() {
    let cases: &[(&str, &[&str])] = &[
        (
            "<r a='&nope;x'>a & b &c d&#0;&#xZ;&#99999999;</r>",
            &[
                "1:13 Entity 'nope' not defined",
                "1:19 xmlParseEntityRef: no name",
                "1:24 EntityRef: expecting ';'",
                "1:30 xmlParseCharRef: invalid xmlChar value 0",
                "1:33 CharRef: invalid hexadecimal value",
                "1:33 xmlParseCharRef: invalid xmlChar value 0",
                "1:46 xmlParseCharRef: character reference out of bounds",
            ],
        ),
        (
            "<r a='1' a='2' xmlns='u' xmlns='v'/>",
            &[
                "1:25 xmlns: URI u is not absolute",
                "1:35 xmlns: URI v is not absolute",
                "1:35 Attribute xmlns redefined",
                "1:35 Attribute a redefined",
            ],
        ),
        (
            "<r a b='1'c='&#60;' d='<'/>",
            &[
                "1:6 Specification mandates value for attribute a",
                "1:6 attributes construct error",
                "1:6 Couldn't find end of Start Tag r line 1",
                "1:6 Extra content at the end of the document",
            ],
        ),
        (
            "<r a='1",
            &[
                "1:8 AttValue: ' expected",
                "1:8 attributes construct error",
                "1:8 Couldn't find end of Start Tag r line 1",
            ],
        ),
        (
            "<r>x ]]> y\n ]]> é ]]> z\x01</r>",
            &[
                "1:4 Sequence ']]>' not allowed in content",
                "2:7 Sequence ']]>' not allowed in content",
                "2:9 Sequence ']]>' not allowed in content",
                "2:14 PCDATA invalid Char value 1",
            ],
        ),
        (
            "<r><!-- a -- b --><!-- é -- c --><!-- d",
            &[
                "1:11 Double hyphen within comment: <!-- a ",
                "1:29 Comment must not contain '--' (double-hyphen)",
                "1:41 Comment not terminated",
                "1:41 Premature end of data in tag r line 1",
            ],
        ),
        (
            "<r><!--é",
            &[
                "1:10 Comment not terminated",
                "1:10 Premature end of data in tag r line 1",
            ],
        ),
        (
            "<r><![CDATA[ab",
            &[
                "1:15 CData section not finished",
                "1:15 Premature end of data in tag r line 1",
            ],
        ),
        (
            "<r><![CDATA[a",
            &[
                "1:14 Unregistered error message",
                "1:14 Premature end of data in tag r line 1",
            ],
        ),
        (
            "<r><??><?p+x?><?p x",
            &[
                "1:6 xmlParsePI : no target name",
                "1:11 ParsePI: PI p space expected",
                "1:20 ParsePI: PI p never end ...",
                "1:20 Premature end of data in tag r line 1",
            ],
        ),
        ("<r><1/></r>", &["1:5 StartTag: invalid element name"]),
        (
            "<?xml version='2.0' encoding='9' standalone='x'<r/>",
            &[
                "1:20 Unsupported version '2.0'",
                "1:31 Invalid XML encoding name",
                "1:31 String not closed expecting \" or '",
                "1:31 parsing XML declaration: '?>' expected",
                "1:52 Start tag expected, '<' not found",
            ],
        ),
        (
            "<?xml version '1.0'?><r/>",
            &[
                "1:15 expected '='",
                "1:15 Malformed declaration expecting version",
                "1:15 Blank needed here",
                "1:15 parsing XML declaration: '?>' expected",
            ],
        ),
        (
            "<?xml encoding=u?><r/>",
            &[
                "1:7 Malformed declaration expecting version",
                "1:7 Blank needed here",
                "1:16 String not started expecting ' or \"",
                "1:16 parsing XML declaration: '?>' expected",
            ],
        ),
        (
            "<?xml version='1.0' encoding='bogus'?><r/>",
            &["1:37 Unsupported encoding bogus"],
        ),
        (
            "<!DOCTYPE><r/>",
            &["1:10 xmlParseDocTypeDecl : no DOCTYPE name !"],
        ),
        (
            "<!DOCTYPE r x><r/>",
            &[
                "1:13 DOCTYPE improperly terminated",
                "1:14 Start tag expected, '<' not found",
            ],
        ),
        (
            "<!DOCTYPE r [<!ENTITY f '&#38;#60;'><!ENTITY e '&f;x<'>\n]><r a='&e;'>&g;</r>",
            &[
                "2:12 '<' in entity 'e' is not allowed in attributes values",
                "2:17 Entity 'g' not defined",
            ],
        ),
        (
            "<!DOCTYPE r [<!NOTATION n SYSTEM 'n'><!ENTITY u SYSTEM 'u' NDATA n><!ENTITY x SYSTEM 'x'>]><r a='&u;&x;'>&u;</r>",
            &[
                "1:80 Entity reference to unparsed entity u",
                "1:80 Attribute references external entity 'x'",
                "1:80 Entity reference to unparsed entity u",
            ],
        ),
        (
            "<!DOCTYPE r [<!ENTITY e 'a\nb'>]><r>&e;\n&e;<a></r>",
            &[
                "3:11 Opening and ending tag mismatch: a line 3 and r",
                "3:11 Premature end of data in tag r line 2",
            ],
        ),
        ("<r xmlns='foo'/>", &["1:15 xmlns: URI foo is not absolute"]),
        (
            "<r xmlns:p='a b' xmlns:q='' xmlns:xml='u' xmlns:xmlns='u'/>",
            &[
                "1:17 xmlns:p: 'a b' is not a valid URI",
                "1:28 xmlns:q: Empty XML namespace is not allowed",
                "1:42 xml namespace prefix mapped to wrong URI",
                "1:58 redefinition of the xmlns prefix is forbidden",
            ],
        ),
        (
            "<r xmlns='http://www.w3.org/2000/xmlns/' xmlns:p='http://www.w3.org/XML/1998/namespace'/>",
            &[
                "1:41 reuse of the xmlns namespace name is forbidden",
                "1:80 xml namespace URI mapped to wrong prefix",
            ],
        ),
        (
            "<r xmlns:p='u:u' xmlns:q='u:u' p:a='1' q:a='2'/>",
            &["1:47 Namespaced Attribute a in 'u:u' redefined"],
        ),
        (
            "<?xml version='1.1'?><r/>",
            &["1:20 Unsupported version '1.1'"],
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(messages(text), *expected, "{text:?}");
    }
}

#[test]
fn a_document_stops_reporting_after_a_hundred_errors() {
    let text = format!("<r>{}</r>", "&x;".repeat(130));
    assert_eq!(messages(&text).len(), 100);
}

#[test]
fn warnings_have_their_own_level_and_do_not_fail_the_parse() {
    let doc = ok("<r xmlns='foo'/>");
    assert_eq!(doc.get(root_element(&doc)).name, "r");
    ok("<r xmlns:p='u:u' xmlns:q='u:u' p:a='1' q:a='2'/>");
    err("<r a='\u{ffff}'/>");
    ok("<!DOCTYPEr><r/>");
    ok("<?xml version='1.0' encoding='UTF-8'standalone='yes'?><r/>");
}
