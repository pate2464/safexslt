//! Tests: exslt functions.

use super::*;

#[test]
fn saxon_failure_prints_the_block_then_a_bare_invalid_expression() {
    // s01/s02 + third_party/libxslt/tests/exslt/saxon/eval.2.err: block1 (the
    // compile failure) THEN block2 = bare "XPath error : Invalid expression"
    // — saxon.c:104's xmlXPathSetError on the eval context, whose `base` is
    // NULL (xpath.c:4850), so no expression line ever follows it.
    let le = crate::streampat::compile_located("1+").unwrap_err();
    let mut expected = safexslt_xpath::parser::libxml_error_block("1+", &le);
    expected.push("XPath error : Invalid expression".to_string());
    assert_eq!(
        expected,
        vec![
            "XPath error : Invalid expression".to_string(),
            "XPath error : Invalid expression".to_string()
        ]
    );
}

#[test]
fn node_set_function_rejects_a_string_argument() {
    // probe 5: XPATH_INVALID_TYPE → the transform fails.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="saxon:node-set('abc')"/></out></xsl:template>"#,
        " xmlns:saxon=\"http://icl.com/saxon\"",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn exsl_node_set_passes_a_node_set_through() {
    // common.c:23-25 → extra.c:141-146 — unchanged.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="count(exsl:node-set(//a))"/></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc><a>1</a><a>2</a></doc>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">2</out>\n"
    );
}

#[test]
fn exsl_node_set_retypes_a_fragment_to_a_node_set() {
    // xmlXPathStackIsNodeSet accepts XPATH_XSLT_TREE too
    // (xpathInternals.h:202-205), so the fragment takes the SAME path as a
    // node-set — the fragment ROOT stays one node (count = 1), NOT a text
    // child. tests/exslt/common/node-set.1's shape.
    let xsl = sheet_ns(
        r#"  <xsl:variable name="t"><a><b/></a></xsl:variable>
  <xsl:template match="/"><out><xsl:value-of select="count(exsl:node-set($t))"/></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">1</out>\n"
    );
}

#[test]
fn exsl_node_set_wraps_a_string_in_a_text_node() {
    // common.c:38-51 — a fresh fragment with ONE text child of the string
    // value; copy-of copies that TEXT node (node-set.3.out prints "test").
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:copy-of select="exsl:node-set('test')"/><xsl:value-of select="count(exsl:node-set('test'))"/></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">test1</out>\n"
    );
}

#[test]
fn exsl_node_set_casts_a_number_and_a_boolean_to_text() {
    // xmlXPathPopString casts every non-node-set type (node-set.3).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="exsl:node-set(5)"/><xsl:value-of select="exsl:node-set(true())"/></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">5true</out>\n"
    );
}

#[test]
fn exsl_node_set_rejects_wrong_arity() {
    // common.c:19-22 — xmlXPathSetArityError.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="exsl:node-set()"/></out></xsl:template>"#,
        EXSL,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn exsl_object_type_names_the_five_types() {
    // common.c:75-92 — and RTF, not "node-set", for a fragment.
    let xsl = sheet_ns(
        r#"  <xsl:variable name="t"><a/></xsl:variable>
  <xsl:template match="/"><out><xsl:value-of select="exsl:object-type('fred')"/><xsl:value-of select="exsl:object-type(93.7)"/><xsl:value-of select="exsl:object-type(true())"/><xsl:value-of select="exsl:object-type(//a)"/><xsl:value-of select="exsl:object-type($t)"/></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc><a/></doc>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">stringnumberbooleannode-setRTF</out>\n"
    );
}

#[test]
fn function_available_sees_the_exsl_module_functions() {
    // functions.c:1036 — the whole registered hash, libexslt's included
    // (extensions.c:631 fills funcHash for the EXSLT modules).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="function-available('exsl:node-set')"/><xsl:value-of select="function-available('exsl:object-type')"/><xsl:value-of select="function-available('exsl:jabberwocky')"/></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">truetruefalse</out>\n"
    );
}

#[test]
fn element_available_sees_the_exsl_document_element() {
    // common.c:120-123 — the module's `document` element.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="element-available('exsl:document')"/></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">true</out>\n"
    );
}

// ------------------------------------------------------------------
// The libexslt SAXON module's runtime-compiled XPath functions
// (libexslt/saxon.c:78-213). Oracle-locked by own/saxon-expression.
// ------------------------------------------------------------------

// The tests below reuse the module's `SAXON` declaration (a little further
// down, with `extension-element-prefixes` — irrelevant for FUNCTIONS, which
// resolve by URI, and harmless here: every assertion reads TEXT only).

#[test]
fn saxon_eval_of_expression_returns_the_value() {
    // saxon.c:78-159 — tests/exslt/saxon/eval.1's shape: `1+1` → 2.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="saxon:eval(saxon:expression('1+1'))"/></out></xsl:template>"#,
        SAXON,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "2");
}

#[test]
fn saxon_evaluate_is_the_expression_then_eval_shorthand() {
    // saxon.c:179-187 — the argument is a STRING here, not a stored
    // expression: it is compiled first (:185) and evaluated (:186).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="saxon:evaluate('concat(&quot;ab&quot;, 1+1)')"/></out></xsl:template>"#,
        SAXON,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "ab2");
}

#[test]
fn saxon_evaluate_uses_the_call_sites_context() {
    // saxon.c:152 — xmlXPathCompiledEval(expr, ctxt->context): the context
    // node, proximity position and size are the CALL SITE's, so a for-each
    // body sees its own node and its own position().
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:for-each select="//a"><xsl:value-of select="saxon:evaluate('name(.)')"/><xsl:value-of select="saxon:evaluate('position()')"/></xsl:for-each></out></xsl:template>"#,
        SAXON,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc><a>1</a><a>2</a></doc>").unwrap()),
        "a1a2"
    );
}

#[test]
fn saxon_evaluate_sees_the_variables_in_scope() {
    // saxon.c:63-72 — the variables are those in scope where the expression
    // is evaluated (the C's TODO says it does NOT conform to SAXON here).
    let xsl = sheet_ns(
        r#"  <xsl:variable name="v" select="'var'"/>
  <xsl:template match="/"><out><xsl:value-of select="saxon:evaluate('$v')"/></out></xsl:template>"#,
        SAXON,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "var");
}

#[test]
fn saxon_expression_is_an_external_object() {
    // saxon.c:117 — xmlXPathReturnExternal; common.c:91-92 names XPATH_USERS
    // "external", which is object-type.1's last line.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="exsl:object-type(saxon:expression('item'))"/></out></xsl:template>"#,
        &format!("{SAXON}{EXSL}"),
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "external");
}

#[test]
fn saxon_eval_rejects_a_non_external_argument() {
    // saxon.c:145-148 — xmlXPathStackIsExternal fails → XPATH_INVALID_TYPE.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="saxon:eval('1+1')"/></out></xsl:template>"#,
        SAXON,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn saxon_expression_of_an_uncompileable_string_fails() {
    // saxon.c:102-106 — xmlXPathCtxtCompile returns NULL → XPATH_EXPR_ERROR.
    for body in [
        "saxon:expression('1+')",
        "saxon:eval(saxon:expression('1+'))",
        "saxon:evaluate('1+')",
        "saxon:expression('')",
    ] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/"><out><xsl:value-of select="{body}"/></out></xsl:template>"#
            ),
            SAXON,
        );
        assert!(
            run(&xsl, "<doc/>").is_err(),
            "expected a failure for {body}"
        );
    }
}

#[test]
fn saxon_functions_reject_wrong_arity() {
    // :84-87 / :140-143 / :180-183 take exactly ONE argument, :203-206 NONE.
    for body in [
        "saxon:expression()",
        "saxon:expression(1,2)",
        "saxon:eval()",
        "saxon:evaluate(1,2)",
        "saxon:systemId('x')",
        "saxon:systemId(1,2)",
    ] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/"><out><xsl:value-of select="{body}"/></out></xsl:template>"#
            ),
            SAXON,
        );
        assert!(
            run(&xsl, "<doc/>").is_err(),
            "expected a failure for {body}"
        );
    }
}

#[test]
fn saxon_system_id_is_the_documents_url_or_the_empty_string() {
    // saxon.c:208-212 — a document with NO URL (parsed from a string here)
    // answers "". The oracle-locked case checks a real path instead.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="concat('[', saxon:systemId(), ']')"/><xsl:value-of select="string-length(saxon:systemId())"/></out></xsl:template>"#,
        SAXON,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "[]0");
}

#[test]
fn function_available_sees_the_saxon_module_functions() {
    // saxon.c:299-318 registers five, INCLUDING `line-number` —
    // all answer true for us; an unregistered name is false.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="function-available('saxon:expression')"/><xsl:value-of select="function-available('saxon:eval')"/><xsl:value-of select="function-available('saxon:evaluate')"/><xsl:value-of select="function-available('saxon:systemId')"/><xsl:value-of select="function-available('saxon:line-number')"/><xsl:value-of select="function-available('saxon:jabberwocky')"/></out></xsl:template>"#,
        SAXON,
    );
    let expected = format!("{}{}{}{}{}{}", true, true, true, true, true, false);
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), expected);
}

// ------------------------------------------------------------------
// `saxon:line-number` (libexslt/saxon.c:235-291). Oracle-locked
// by own/lineno (+ root0 / rtf / arity).
// ------------------------------------------------------------------

#[test]
fn saxon_line_number_is_the_nodes_source_line() {
    // :285-288 — an element answers the line its start tag ends on.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="saxon:line-number(/doc)"/>:<xsl:value-of select="saxon:line-number(/doc/elem)"/></out></xsl:template>"#,
        SAXON,
    );
    // doc on line 1, elem on line 2.
    assert_eq!(
        text_of(&run(&xsl, "<doc>\n<elem/>\n</doc>").unwrap()),
        "1:2"
    );
}

#[test]
fn saxon_line_number_of_the_root_context_node_is_minus_one() {
    // :238 + xmlGetLineNo — the document node carries no line → -1.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="saxon:line-number()"/></out></xsl:template>"#,
        SAXON,
    );
    assert_eq!(text_of(&run(&xsl, "<doc>\n<elem/>\n</doc>").unwrap()), "-1");
}

#[test]
fn saxon_line_number_of_an_empty_node_set_is_minus_one() {
    // :255 — nodeNr == 0 → no node → -1.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="saxon:line-number(//nope)"/></out></xsl:template>"#,
        SAXON,
    );
    assert_eq!(text_of(&run(&xsl, "<doc>\n<elem/>\n</doc>").unwrap()), "-1");
}

#[test]
fn saxon_line_number_rejects_an_rtf_argument() {
    // :246-251 — a result tree fragment is not XPATH_NODESET → INVALID_TYPE.
    let xsl = sheet_ns(
        r#"  <xsl:variable name="rtf"><xsl:text>x</xsl:text></xsl:variable>
  <xsl:template match="/"><out><xsl:value-of select="saxon:line-number($rtf)"/></out></xsl:template>"#,
        SAXON,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn saxon_line_number_rejects_more_than_one_argument() {
    // :263-269 — nargs > 1 → INVALID_ARITY.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="saxon:line-number(/doc, /doc)"/></out></xsl:template>"#,
        SAXON,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn saxon_line_number_of_an_attribute_is_its_element_line() {
    // xmlGetLineNo falls an attribute through to its parent; this code stamps
    // the attribute with the element's line, so the answer is the same.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="saxon:line-number(/doc/elem/@a)"/></out></xsl:template>"#,
        SAXON,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc>\n<elem a=\"1\"/>\n</doc>").unwrap()),
        "2"
    );
}

#[test]
fn saxon_line_number_takes_the_first_node_in_document_order() {
    // :255-262 — the reducer is a document-order MINIMUM; a union given
    // child-first still answers the ancestor's line.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="saxon:line-number(/doc/elem | /doc)"/></out></xsl:template>"#,
        SAXON,
    );
    assert_eq!(text_of(&run(&xsl, "<doc>\n<elem/>\n</doc>").unwrap()), "1");
}

#[test]
fn crypto_md5_and_sha1_answer_the_digest_as_hex() {
    // :516-537 / :546-567 — lowercase hex of the digest. The values are the
    // judge's own (`crypto:md5('abc')`, `crypto:sha1('abc')`).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="crypto:md5('abc')"/><xsl:value-of select="crypto:sha1('abc')"/></out></xsl:template>"#,
        CRYPTO,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc/>").unwrap()),
        "900150983cd24fb0d6963f7d28e17f72a9993e364706816aba3e25717850c26c9cd0d89d"
    );
}

#[test]
fn crypto_md4_answers_the_digest_as_hex() {
    // :486-507. Windows CryptoAPI implements the standard MD4, so the
    // judge's value IS RFC 1320's.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="crypto:md4('abc')"/></out></xsl:template>"#,
        CRYPTO,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc/>").unwrap()),
        "a448017aaf21d8525fc10ae87aa6729d"
    );
}

#[test]
fn crypto_hashes_an_empty_string_to_the_empty_string() {
    // :470-474 — `exsltCryptoPopString` returns 0 for an empty string and
    // the caller answers `xmlXPathReturnEmptyString` WITHOUT hashing. Probe:
    // the judge prints nothing for `crypto:md4('')`, `crypto:md5('')` and
    // `crypto:sha1('')`, rc 0.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out>[<xsl:value-of select="crypto:md4('')"/>|<xsl:value-of select="crypto:md5('')"/>|<xsl:value-of select="crypto:sha1('')"/>]</out></xsl:template>"#,
        CRYPTO,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "[||]");
}

#[test]
fn crypto_hashes_any_value_through_its_string_cast() {
    // :467 — `xmlXPathPopString` casts ANY value: a node-set answers its
    // string-value, a number its XPath number format, a boolean its name.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="crypto:md5(/doc/node)"/><xsl:value-of select="crypto:md5(42)"/><xsl:value-of select="crypto:sha1(true())"/></out></xsl:template>"#,
        CRYPTO,
    );
    // md5("hello") + md5("42") + sha1("true"), all read off the judge.
    assert_eq!(
        text_of(&run(&xsl, "<doc><node>hello</node></doc>").unwrap()),
        "5d41402abc4b2a76b9719d911017c592a1d0c6e83f027327d8461063f4ac58a65ffe533b830f08a0326348a9160afafc8ada44db"
    );
}

#[test]
fn crypto_hashes_reject_zero_and_three_arguments() {
    // :462-464 — `exsltCryptoPopString` accepts 1 or 2 only; anything else
    // is `xmlXPathSetArityError`, which fails the transform on its own
    // (probe: "Invalid number of arguments", rc 10).
    for select in ["crypto:md5()", "crypto:sha1('a', 'b', 'c')"] {
        let xsl = sheet_ns(
            &format!(
                "  <xsl:template match=\"/\"><out><xsl:value-of select=\"{select}\"/></out></xsl:template>"
            ),
            CRYPTO,
        );
        assert!(run(&xsl, "<doc/>").is_err(), "{select}");
    }
}

#[test]
fn crypto_hashes_trip_the_stack_error_on_a_second_argument() {
    // :467 pops only the FIRST argument, so a second one stays on
    // libxml2's value stack and the expression ends with valueNr != 1 →
    // XPATH_STACK_ERROR (xpath.c:11942-11944). Oracle-locked by
    // own/hash-two-args (a both-fail case: we must fail too).
    for select in [
        "crypto:md5('abc', 'ignored')",
        "concat(crypto:md5('abc', 'ignored'), 'tail')",
    ] {
        let xsl = sheet_ns(
            &format!(
                "  <xsl:template match=\"/\"><out><xsl:value-of select=\"{select}\"/></out></xsl:template>"
            ),
            CRYPTO,
        );
        assert!(run(&xsl, "<doc/>").is_err(), "{select}");
    }
}

#[test]
fn function_available_sees_the_crypto_hashes() {
    // crypto.c:775-792 registers five names and NO elements. All five answer true (the two `rc4_*`
    // flipped latered); `element-available` is false for every one of them, probed (fa_enc/fa_dec
    // true, ea_enc false).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="function-available('crypto:md4')"/><xsl:value-of select="function-available('crypto:md5')"/><xsl:value-of select="function-available('crypto:sha1')"/><xsl:value-of select="function-available('crypto:rc4_encrypt')"/><xsl:value-of select="function-available('crypto:rc4_decrypt')"/><xsl:value-of select="function-available('crypto:jabberwocky')"/><xsl:value-of select="element-available('crypto:md5')"/><xsl:value-of select="element-available('crypto:rc4_encrypt')"/></out></xsl:template>"#,
        CRYPTO,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc/>").unwrap()),
        "truetruetruetruetruefalsefalsefalse"
    );
}

// ------------------------------------------------------------------
// The libexslt CRYPTO module's `crypto:rc4_encrypt` / `crypto:rc4_decrypt`
// (libexslt/crypto.c:576-664 / :673-767). Every expected value below was READ OFF THE JUDGE with
// real xsltproc — on Windows; the RC4 values that differ per platform were re-read on the LINUX
// judge too (`v2.xsl` + crypt.1.xsl), because the cipher key derivation is platform-split
// (`crate::crypto::rc4_key`).
// ------------------------------------------------------------------

/// The two arguments, in the C's order: `key` FIRST, `str` SECOND (:591/:600 pop `str` first off
/// libxml2's LIFO stack). The ciphertexts are the judge's own ON THAT PLATFORM (the key derivation
/// differs — [`crate::crypto::rc4_key`]): Windows our probes, Linux our probes.
#[test]
fn rc4_encrypt_takes_the_key_first_and_the_string_second() {
    let vectors: &[(&str, &str)] = if cfg!(windows) {
        &[
            (
                "crypto:rc4_encrypt('open_sesame','Ali Baba and the forty thieves')",
                "bfeb51fab5dc7c6e2f8ce1c0c5cb74f5384f34d86aa539d155aab3416919",
            ),
            ("crypto:rc4_encrypt('open_sesame','secret')", "8de25ba892c9"),
            ("crypto:rc4_encrypt('hello','secret')", "1d81f06e57d8"),
        ]
    } else {
        &[
            (
                "crypto:rc4_encrypt('open_sesame','Ali Baba and the forty thieves')",
                "ac81e5869f1cd55ee7146e347b26cdd25274e871f98ea1b8698ea99543db",
            ),
            ("crypto:rc4_encrypt('open_sesame','secret')", "9e88efd4b809"),
            ("crypto:rc4_encrypt('hello','secret')", "976a7819dc08"),
        ]
    };
    for &(body, want) in vectors {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/"><out><xsl:value-of select="{body}"/></out></xsl:template>"#
            ),
            CRYPTO,
        );
        assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), want, "{body}");
    }
}

/// An encrypt/decrypt round trip answers the original string (:639-653 then
/// :735-756). Probed: `rc4_decrypt('open_sesame', rc4_encrypt('open_sesame',
/// 'Ali Baba and the forty thieves'))` = the plaintext, rc 0.
#[test]
fn rc4_decrypt_reverses_rc4_encrypt() {
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="crypto:rc4_decrypt('open_sesame', crypto:rc4_encrypt('open_sesame','Ali Baba and the forty thieves'))"/></out></xsl:template>"#,
        CRYPTO,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc/>").unwrap()),
        "Ali Baba and the forty thieves"
    );
}

/// The two EMPTY-argument branches DIFFER, and the difference is the point:
/// * an empty `str` returns at :594-598 WITHOUT popping `key`, so the value
///   stack keeps a leftover and the call raises `XPATH_STACK_ERROR` — NOT the
///   empty string. Probed: `rc4_encrypt('key','')` and `rc4_decrypt('key','')`
///   both answer "Stack usage error", rc 10, no result.
/// * an empty `key` pops BOTH (:600-608) and answers the empty string, rc 0.
///   Probed: `rc4_encrypt('','data')` and `rc4_decrypt('','ab')` print nothing.
#[test]
fn rc4_empty_string_trips_the_stack_error_but_an_empty_key_does_not() {
    for body in [
        "crypto:rc4_encrypt('key','')",
        "crypto:rc4_decrypt('key','')",
        "concat(crypto:rc4_encrypt('key',''),'tail')",
    ] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/"><out><xsl:value-of select="{body}"/></out></xsl:template>"#
            ),
            CRYPTO,
        );
        assert!(run(&xsl, "<doc/>").is_err(), "{body}");
    }
    for body in [
        "crypto:rc4_encrypt('','data')",
        "crypto:rc4_decrypt('','ab')",
    ] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/"><out>[<xsl:value-of select="{body}"/>]</out></xsl:template>"#
            ),
            CRYPTO,
        );
        assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "[]", "{body}");
    }
}

/// Arity is EXACTLY two (:585-588, :682-685). Probed judge:
/// `crypto:rc4_encrypt('a','b','c')` → "Invalid number of arguments", rc 10.
#[test]
fn rc4_rejects_zero_and_three_arguments() {
    for body in [
        "crypto:rc4_encrypt()",
        "crypto:rc4_decrypt('a')",
        "crypto:rc4_encrypt('a','b','c')",
    ] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/"><out><xsl:value-of select="{body}"/></out></xsl:template>"#
            ),
            CRYPTO,
        );
        assert!(run(&xsl, "<doc/>").is_err(), "{body}");
    }
}

/// A key longer than `RC4_KEY_LENGTH` (128) is rejected (:620-626). Probed:
/// a 200-byte key logs "key size too long or key broken", rc 10, no result —
/// while a key of EXACTLY 128 bytes encrypts normally (the judge ran both in
/// one sheet and only the 200-byte one failed).
#[test]
fn rc4_rejects_a_key_longer_than_128_bytes_but_accepts_exactly_128() {
    let xsl = sheet_ns(
        &format!(
            r#"  <xsl:template match="/"><out><xsl:value-of select="crypto:rc4_encrypt('{k128}','data')"/></out></xsl:template>"#,
            k128 = "K".repeat(128),
        ),
        CRYPTO,
    );
    assert!(run(&xsl, "<doc/>").is_ok());

    let xsl = sheet_ns(
        &format!(
            r#"  <xsl:template match="/"><out><xsl:value-of select="crypto:rc4_encrypt('{k200}','data')"/></out></xsl:template>"#,
            k200 = "L".repeat(200),
        ),
        CRYPTO,
    );
    // The run FAILS. It now fails on the C's OWN text, logged by
    // the function itself (`TransformContext::note_fn_stop`) — see
    // `the_long_key_logs_the_c_s_pair_and_no_site_line_beside_it` below.
    assert!(run(&xsl, "<doc/>").is_err());
}

/// `rc4_decrypt`'s hex decoding (:735 → `exsltCryptoHex2Bin`, crypto.c:77-104). Both roads read the
/// same BYTES — `'abc'` is an ODD length, so the C reads the string's NUL terminator for the last
/// nibble and decrypts `[0xAB, 0xC0]`; `'zz'` is not hex, so both nibbles read 0 and ONE byte
/// decrypts. What the cipher ANSWERS differs by the platform key derivation
/// ([`crate::crypto::rc4_key`]): Windows decrypts them to "UG" and "^"; Linux decrypts `[0xAB,
/// 0xC0]` to "F-" and the single 0x00 byte of 'zz' to 0xF1 — NOT valid UTF-8 — so that run FAILS
/// (the pair raises the state and the result is nulled, transform.c:6173; the Linux judge answers
/// rc 9, "Invalid UTF-8").
#[test]
fn rc4_decrypt_reads_odd_and_non_hex_strings() {
    let odd = if cfg!(windows) { "UG" } else { "F-" };
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="crypto:rc4_decrypt('open_sesame','abc')"/></out></xsl:template>"#,
        CRYPTO,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), odd);

    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="crypto:rc4_decrypt('key','zz')"/></out></xsl:template>"#,
        CRYPTO,
    );
    if cfg!(windows) {
        assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "^");
    } else {
        assert!(run(&xsl, "<doc/>").is_err());
    }
}

/// The decrypt result is NUL-TERMINATED (:747) and both `xmlCheckUTF8` (:749) and `xmlStrdup`
/// (:755) STOP there, so a NUL INSIDE the plaintext truncates the answer instead of failing it.
/// Probed with a key whose PLATFORM keystream starts 0x00, so '00ffff' decrypts to a leading NUL:
/// Windows 91 'K's, Linux "B" (the judge answers "[]after"). Either way the answer is the EMPTY
/// string with rc 0, and the run CONTINUES.
#[test]
fn rc4_decrypt_truncates_at_a_nul_inside_the_plaintext() {
    let k = if cfg!(windows) {
        "K".repeat(91)
    } else {
        "B".to_string()
    };
    let xsl = sheet_ns(
        &format!(
            r#"  <xsl:template match="/"><out>[<xsl:value-of select="crypto:rc4_decrypt('{k}','00ffff')"/>]<xsl:value-of select="'after'"/></out></xsl:template>"#,
            k = k,
        ),
        CRYPTO,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "[]after");
}

/// A plaintext that is not valid UTF-8 logs "Invalid UTF-8" and answers the empty string WITHOUT
/// setting STOPPED, so the result is still nulled: probed rc 9, no result.
#[test]
fn rc4_decrypt_of_invalid_utf8_fails_the_run() {
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="crypto:rc4_decrypt('open_sesame','ff00e7f8f9fafbfcfdfeff00112233445566778899aabbccddeeff00')"/></out></xsl:template>"#,
        CRYPTO,
    );
    // The run FAILS — the pair raises the STATE (xsltutils.c:770-772) and the
    // result is nulled for any non-OK state (transform.c:6171-6175). The text is now the C's OWN
    // "Invalid UTF-8", not the generic
    // "XPath evaluation returned no result." an `Err` unwind printed.
    assert!(run(&xsl, "<doc/>").is_err());
}

/// crypto.c:749-756 is a LOG-ONLY raiser: it logs and answers the empty string with NO
/// `ctxt->error` and NO `XSLT_STATE_STOPPED`, so the state stays ERROR and `CHECK_STOPPED` (which
/// tests STOPPED only, xsltInternals.h:1811) does NOT fire — the walk goes ON and a LATER
/// `<xt:document>` still writes its file. Probed 2/3: the judge answers rc 9, empty stdout and
/// files=['out.xml'] on BOTH roads (a later apply-templates and the SAME sequence constructor);
/// before the port ours raised, answered rc 10 with an extra "XPath evaluation returned no result."
/// pair and wrote NOTHING.
///
/// The run STILL fails, so the value the function answers is unobservable —
/// the FILE is the pin.
#[test]
fn an_invalid_utf8_rc4_plaintext_lets_the_walk_continue() {
    let bad = "ff00e7f8f9fafbfcfdfeff00112233445566778899aabbccddeeff00";
    let child = tmp_path("crypto-utf8-continue");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xsl:value-of select="crypto:rc4_decrypt('open_sesame','{bad}')"/></r><xt:document href="{child}"><d>d</d></xt:document></xsl:template>"#
        ),
        // BOTH modules' declarations: `xt` for the write, `crypto` for the call.
        &format!("{XT}{CRYPTO}"),
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("exsltCryptoRc4DecryptFunction: Invalid UTF-8"),
        "expected the C's own text, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write AFTER the failing decrypt must still happen"
    );
}

// ------------------------------------------------------------------
// The libexslt DYNAMIC module's `dyn:evaluate`
// (libexslt/dynamic.c:46-86). Oracle-locked by own/dyn-evaluate.
// ------------------------------------------------------------------

#[test]
fn dyn_evaluate_returns_the_value_of_the_expression() {
    // dynamic.c:73 — xmlXPathEval parses AND evaluates, and :78 pushes the
    // result whatever its type. Probe s1/s5: '1+2' → 3, "'hello'" → hello,
    // 'true()' → true, 'count(//a)' → 1.
    for (body, want) in [
        ("dyn:evaluate('1+2')", "3"),
        ("dyn:evaluate('&quot;hello&quot;')", "hello"),
        ("dyn:evaluate('true()')", "true"),
        ("dyn:evaluate('count(//a)')", "1"),
    ] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/doc"><out><xsl:value-of select="{body}"/></out></xsl:template>"#
            ),
            DYN,
        );
        assert_eq!(
            text_of(&run(&xsl, "<doc><a>1</a></doc>").unwrap()),
            want,
            "for {body}"
        );
    }
}

#[test]
fn dyn_evaluate_of_an_empty_string_is_an_empty_node_set() {
    // dynamic.c:62-66 — `!xmlStrlen(str)` answers xmlXPathNewNodeSet(NULL),
    // NOT an error: the run SUCCEEDS and prints nothing.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out>[<xsl:value-of select="dyn:evaluate('')"/>]</out></xsl:template>"#,
        DYN,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "[]");
}

#[test]
fn dyn_evaluate_of_a_failing_expression_is_an_empty_node_set() {
    // dynamic.c:79-83 — the DIVERGENCE from saxon:evaluate: a
    // broken expression is a GENERIC error + an EMPTY NODE-SET, so the
    // transform keeps going. Probe s1 e2/e11 and s5 n5 (`1/0` → libxml2's
    // divide-by-zero error, swallowed the same way) all answer "" with rc 0.
    for body in [
        "dyn:evaluate('1+')",
        "dyn:evaluate('nosuchprefix:x')",
        "dyn:evaluate('bad(')",
        "dyn:evaluate('1/0')",
    ] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/doc"><out>[<xsl:value-of select="{body}"/>]</out></xsl:template>"#
            ),
            DYN,
        );
        assert_eq!(
            text_of(&run(&xsl, "<doc><a>1</a></doc>").unwrap()),
            "[]",
            "for {body}"
        );
    }
}

#[test]
fn dyn_evaluate_uses_the_call_sites_context() {
    // dynamic.c:73 — `xmlXPathEval(str, ctxt->context)` is the CALL SITE's
    // context, the same shape as saxon:evaluate (saxon.c:152).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/doc"><out><xsl:for-each select="a"><xsl:value-of select="dyn:evaluate('name()')"/><xsl:value-of select="dyn:evaluate('position()')"/></xsl:for-each></out></xsl:template>"#,
        DYN,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc><a>1</a><a>2</a></doc>").unwrap()),
        "a1a2"
    );
}

#[test]
fn dyn_evaluate_sees_the_variables_in_scope() {
    // The variables and the prefix resolver are the transform's — the same
    // reasoning as saxon.c:63-72.
    let xsl = sheet_ns(
        r#"  <xsl:variable name="v" select="'var'"/>
  <xsl:template match="/"><out><xsl:value-of select="dyn:evaluate('$v')"/></out></xsl:template>"#,
        DYN,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "var");
}

#[test]
fn dyn_evaluate_of_a_node_set_argument_uses_its_string_value() {
    // dynamic.c:60 — xmlXPathPopString casts EVERY type (probe s1 e15:
    // `dyn:evaluate(//a)` → "1" → the number 1).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/doc"><out><xsl:value-of select="dyn:evaluate(//a)"/></out></xsl:template>"#,
        DYN,
    );
    assert_eq!(text_of(&run(&xsl, "<doc><a>1</a></doc>").unwrap()), "1");
}

#[test]
fn dyn_evaluate_rejects_wrong_arity() {
    // dynamic.c:53-59 — exactly ONE argument; `ctxt->error =
    // XPATH_INVALID_ARITY` fails the transform. Oracle: rc 10 for both,
    // which our InvalidArity reproduces.
    for body in ["dyn:evaluate()", "dyn:evaluate('a','b')"] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/"><out><xsl:value-of select="{body}"/></out></xsl:template>"#
            ),
            DYN,
        );
        assert!(
            run(&xsl, "<doc/>").is_err(),
            "expected a failure for {body}"
        );
    }
}

#[test]
fn dyn_evaluate_wrong_arity_logs_the_context_line_and_the_typo_message() {
    // dynamic.c:53-59 — xsltPrintErrorContext prints the `runtime error:`
    // context line of ctxt->inst, then xsltGenericError's "dyn:evalute() :
    // invalid number of args %d" (the C's OWN typo "evalute"), then
    // `ctxt->error = XPATH_INVALID_ARITY`. NEITHER line is an
    // xsltTransformError, so NEITHER raises state; both are BARE
    // (note_bare_line) and land BEFORE the value-of site's own pair. No
    // stylesheet URL in the library tests, so the context line is name-only.
    // the difftest case b-dyn-arity pins it end to
    // end against the judge.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="dyn:evaluate('a','b')"/></out></xsl:template>"#,
        DYN,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            "runtime error: element value-of\n\
                 dyn:evalute() : invalid number of args 2\n\
                 runtime error: element value-of\n\
                 XPath evaluation returned no result."
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn dyn_evaluate_recursion_answers_an_empty_node_set() {
    // dynamic.c:71 bumps the budget by 5 per call and xpath.c:9092 trips at
    // MAX_RECURSION_DEPTH, so a self-referential expression unwinds into the
    // :79-83 empty-node-set arm instead of failing. This is exactly
    // exslt/dynamic/recursion's `eval` half (oracle rc 0, `<result/>`).
    //
    // ON A BIG STACK ([`on_deep_stack`]): MAX/5 = 200 levels on
    // libtest's 2 MiB thread is the same boundary its sibling
    // `dyn_map_recursion_answers_an_empty_node_set` died on, so both roads move
    // together rather than waiting to be the next gate failure.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/doc"><out><xsl:apply-templates select="e"/></out></xsl:template>
  <xsl:template match="e"><v>[<xsl:value-of select="dyn:evaluate(.)"/>]</v></xsl:template>"#,
        DYN,
    );
    let out = on_deep_stack(move || run(&xsl, "<doc><e>dyn:evaluate(.)</e></doc>")).unwrap();
    assert_eq!(text_of(&out), "[]");
}

#[test]
fn function_available_sees_both_dyn_functions_and_element_available_sees_nothing() {
    // dynamic.c:287-296 registers TWO functions and NO elements — both are
    // answered by CtxtFns::lookup now, so all four probes
    // match the oracle (probed: evaluate/map true, element-available false).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="function-available('dyn:evaluate')"/><xsl:value-of select="function-available('dyn:map')"/><xsl:value-of select="element-available('dyn:evaluate')"/><xsl:value-of select="function-available('dyn:jabberwocky')"/></out></xsl:template>"#,
        DYN,
    );
    let expected = format!("{}{}{}{}", true, true, false, false);
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), expected);
}

#[test]
fn dyn_map_folds_each_kind_of_sub_result() {
    // dynamic.c:189-257 — the four fold arms. The scalar arms each build one
    // `<exsl:*>` child of the container with its OWN exsl declaration; the
    // text child is always present (probe p3: even "" prints
    // `<exsl:string ...></exsl:string>`). dynmap.out shapes: `name()` →
    // string, `count(*)` → number ("9"/"0" via format_number),
    // `string-length(name()) > 3` → boolean ("true").
    let xsl = sheet_ns(
        r#"  <xsl:template match="/doc"><out><xsl:copy-of select="dyn:map(*, 'name()')"/><xsl:copy-of select="dyn:map(*, 'count(*)')"/><xsl:copy-of select="dyn:map(*, 'true()')"/><xsl:copy-of select="dyn:map(*, 'false()')"/></out></xsl:template>"#,
        DYNX,
    );
    let out = run(&xsl, "<doc><a/><b/></doc>").unwrap();
    assert_eq!(
        ser(&out),
        "<out><exsl:string xmlns:exsl=\"http://exslt.org/common\">a</exsl:string><exsl:string xmlns:exsl=\"http://exslt.org/common\">b</exsl:string><exsl:number xmlns:exsl=\"http://exslt.org/common\">0</exsl:number><exsl:number xmlns:exsl=\"http://exslt.org/common\">0</exsl:number><exsl:boolean xmlns:exsl=\"http://exslt.org/common\">true</exsl:boolean><exsl:boolean xmlns:exsl=\"http://exslt.org/common\">true</exsl:boolean><exsl:boolean xmlns:exsl=\"http://exslt.org/common\"></exsl:boolean><exsl:boolean xmlns:exsl=\"http://exslt.org/common\"></exsl:boolean></out>\n"
    );
}

#[test]
fn dyn_map_node_set_arm_dedups_and_keeps_insertion_order() {
    // dynamic.c:190-197 — xmlXPathNodeSetAdd: pointer dedup, append, NO
    // sort. Probe p5: `dyn:map(*, '..')` over three siblings answers the
    // SAME parent ONCE (a one-node node-set), and `position()`/`last()`
    // see proximity 1..3 and contextSize 3 (:161-167) — "1/3","2/3","3/3".
    let xsl = sheet_ns(
        r#"  <xsl:template match="/doc"><out><xsl:copy-of select="dyn:map(//a, '..')"/><xsl:for-each select="dyn:map(//a, 'concat(position(), &quot;/&quot;, last())')"><v><xsl:value-of select="."/></v></xsl:for-each></out></xsl:template>"#,
        DYNX,
    );
    let out = run(&xsl, "<doc><a>1</a><a>2</a><a>3</a></doc>").unwrap();
    // The deduped parent is `<doc>` — copy-of prints it with its children;
    // the for-each body runs once per folded `<exsl:string>` child, whose
    // string value is its text.
    assert_eq!(
        ser(&out),
        "<out><doc><a>1</a><a>2</a><a>3</a></doc><v>1/3</v><v>2/3</v><v>3/3</v></out>\n"
    );
}

#[test]
fn dyn_map_swallows_empty_string_broken_expression_and_per_node_errors() {
    // dynamic.c:139-141 — the empty string and a failed compile both go to
    // cleanup with the :125 EMPTY node-set, rc 0 (probes p6/p6b: '', 'bad(',
    // '1/0'). A per-node evaluation FAILURE (:187-188) contributes nothing
    // and the loop continues — the other nodes still fold.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/doc"><out>[<xsl:value-of select="dyn:map(//a, '')"/>][<xsl:value-of select="dyn:map(//a, 'bad(')"/>][<xsl:value-of select="dyn:map(//a, '1/0')"/>]<xsl:copy-of select="dyn:map(//a, 'nosuchprefix:x')"/><xsl:copy-of select="dyn:map(//a, 'name()')"/></out></xsl:template>"#,
        DYNX,
    );
    let out = run(&xsl, "<doc><a>1</a></doc>").unwrap();
    // Three swallowed shapes (empty string, broken expression, divide by
    // zero) each answer the empty node-set; `nosuchprefix:x` fails per node
    // (UndefinedPrefix → subResult NULL) → nothing; `name()` still folds.
    // The transform SUCCEEDS (rc 0) throughout.
    assert_eq!(
        ser(&out),
        "<out>[][][]<exsl:string xmlns:exsl=\"http://exslt.org/common\">a</exsl:string></out>\n"
    );
}

#[test]
fn dyn_map_rejects_wrong_arity_and_non_node_set_first_argument() {
    // dynamic.c:113-116 (arity) and :121-123 (PopNodeSet: XPATH_INVALID_TYPE
    // for a scalar / External first argument — probe p1: string arg → rc 10;
    // probe p2: three args → rc 10). Both fail the transform.
    for body in [
        "dyn:map(//a)",
        "dyn:map(//a, 'name()', 'extra')",
        "dyn:map('str', 'name()')",
    ] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/doc"><out><xsl:value-of select="{body}"/></out></xsl:template>"#
            ),
            DYN,
        );
        assert!(
            run(&xsl, "<doc><a/></doc>").is_err(),
            "expected a failure for {body}"
        );
    }
}

#[test]
fn dyn_map_maps_a_result_tree_fragment_as_one_container_root_node() {
    // :121 — PopNodeSet accepts XPATH_XSLT_TREE, and libxslt wraps an RTF
    // via xmlXPathNewValueTree((xmlNodePtr)container) = ONE node (the
    // container root). Probe p3: `dyn:map($rtf, 'name()')` answers ONE
    // empty `<exsl:string ...></exsl:string>` — name() of a document node.
    let xsl = sheet_ns(
        r#"  <xsl:variable name="t"><a key="k">v</a></xsl:variable>
  <xsl:template match="/"><out><xsl:copy-of select="dyn:map($t, 'name()')"/></out></xsl:template>"#,
        DYNX,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out><exsl:string xmlns:exsl=\"http://exslt.org/common\"></exsl:string></out>\n"
    );
}

#[test]
fn dyn_map_recursion_answers_an_empty_node_set() {
    // The self-referential shape of exslt/dynamic/recursion (`dyn:map(., .)`
    // over `<map>`): the chain trips the shared dyn_depth budget and unwinds
    // into the :139-141 empty-node-set arm instead of failing (probe p7,
    // oracle rc 0 `<result/>`).
    //
    // ON A BIG STACK ([`on_deep_stack`]) — THIS is the test the
    // gate died on. The chain is MAX_RECURSION_DEPTH/5 = 200 dyn levels and
    // `dyn:map`'s level costs more stack than `dyn:evaluate`'s (it builds a
    // container and folds), so on libtest's 2 MiB thread it lands right AT the
    // limit: `STATUS_STACK_OVERFLOW` 0xc00000fd, which aborts the whole test
    // binary. It is FLAKY, not broken — the same diff passed and failed across
    // three gate runs (iterations 484-485) and `cargo test --workspace` alone
    // passed while the gate failed twice. The product never sees this road:
    // `transform` runs on the 64 MiB TRANSFORM_STACK worker. The assertion and
    // the road (`apply_stylesheet`) are unchanged; only the thread's stack moved.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/doc"><out><xsl:apply-templates select="map"/></out></xsl:template>
  <xsl:template match="map"><v>[<xsl:value-of select="dyn:map(., .)"/>]</v></xsl:template>"#,
        DYN,
    );
    let out = on_deep_stack(move || run(&xsl, "<doc><map>dyn:map(., .)</map></doc>")).unwrap();
    assert_eq!(text_of(&out), "[]");
}

#[test]
fn dyn_map_maps_namespace_nodes_through_their_owner_element() {
    // :170-185 — a namespace node's context doc comes from its owner
    // (`ns->next`); dynmap's `<namespace>` arm: `dyn:map(namespace::*,
    // 'name(/*)')` answers ONE `<exsl:string>dynmap</exsl:string>` for a
    // root with no declarations (the xml hit resolves through the axis
    // context node). p4 probes the count shapes against the oracle.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/doc"><out><xsl:copy-of select="dyn:map(//d:e, 'name(/*)')"/><ns><xsl:copy-of select="dyn:map(., 'namespace::*')"/></ns></out></xsl:template>"#,
        &format!("{DYNX} xmlns:d=\"urn:d\""),
    );
    let out = run(&xsl, "<doc xmlns:d=\"urn:d\"><d:e/></doc>").unwrap();
    // `//d:e` folds `name(/*)` once → one `<exsl:string>`. The root's own
    // namespace axis answers the xml hit + the d declaration → 2 namespace
    // nodes, each resolving its owner element (:170-185) and folding
    // `name(/*)` = "doc". The copy-of lands in `<ns>` (childless — copying
    // ns nodes into an element that HAS children is the transform.c:1532
    // error, oracle rc 9); the d declaration is already in scope
    // (inherited on the result root) and the xml hit is predefined, so
    // `<ns/>` carries nothing. Oracle-verified byte-for-byte.
    assert_eq!(
        ser(&out),
        "<out xmlns:d=\"urn:d\"><exsl:string xmlns:exsl=\"http://exslt.org/common\">doc</exsl:string><ns/></out>\n"
    );
}

#[test]
fn tokenize_scan_splits_on_the_delimiters_characters() {
    // strings.c:70-106 — tokenize.1/3's shapes: the default set is
    // \t\r\n space (:46); consecutive delimiters DISCARD the empty token
    // between them (:85-89); a multi-character delimiter is a SET OF
    // CHARACTERS (:82-83), not a substring.
    assert_eq!(
        tokenize_scan("2001-06-03T11:40:23", "-T:"),
        vec!["2001", "06", "03", "11", "40", "23"]
    );
    assert_eq!(
        tokenize_scan("date math str", "\t\r\n "),
        vec!["date", "math", "str"]
    );
    assert_eq!(
        tokenize_scan("a\tb\nc d", "\t\r\n "),
        vec!["a", "b", "c", "d"]
    );
    assert_eq!(tokenize_scan("a,,b", ","), vec!["a", "b"]);
    assert_eq!(tokenize_scan("/foo/bar", "/"), vec!["foo", "bar"]);
    assert_eq!(tokenize_scan("//foo/bar", "/"), vec!["foo", "bar"]);
    assert_eq!(tokenize_scan("foo/bar//", "/"), vec!["foo", "bar"]);
    assert_eq!(tokenize_scan("aXXb", "XY"), vec!["a", "b"]);
    // An EMPTY delimiter emits ONE TOKEN PER CHARACTER (:72-81) — and the
    // character stays whole (oracle: tokenize('aé','') → a, é).
    assert_eq!(tokenize_scan("ab", ""), vec!["a", "b"]);
    assert_eq!(tokenize_scan("aé", ""), vec!["a", "é"]);
    // The empty string and an all-delimiter string answer NOTHING.
    assert_eq!(tokenize_scan("", " "), Vec::<String>::new());
    assert_eq!(tokenize_scan("  ", " "), Vec::<String>::new());
}

#[test]
fn tokenize_answers_a_node_set_that_serializes_as_token_elements() {
    // tokenize.1's shape — copy-of writes the <token> elements; the content
    // is escaped by the serializer (`<token>a&amp;b</token>`), and the
    // default delimiter set is \t\r\n space (tokenize.1's `str:tokenize(
    // 'date math str')` line).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:copy-of select="str:tokenize('a&amp;b-c', '-')"/><xsl:copy-of select="str:tokenize('x y')"/><xsl:copy-of select="str:tokenize('a&#x09;b')"/></out></xsl:template>"#,
        STR,
    );
    assert_eq!(
        ser(&run(&xsl, "<doc/>").unwrap()),
        "<out><token>a&amp;b</token><token>c</token><token>x</token><token>y</token><token>a</token><token>b</token></out>\n"
    );
}

#[test]
fn tokenize_for_each_walks_the_tokens_in_order() {
    // tokenize.2's shape — for-each + value-of per token; strings4's shape —
    // value-of ON THE NODE-SET answers the FIRST token's string value.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:for-each select="str:tokenize('This is strange behavior', ' ')"><tok><xsl:value-of select="."/></tok></xsl:for-each><first>[<xsl:value-of select="str:tokenize('one two three', ' ')"/>]</first></out></xsl:template>"#,
        STR,
    );
    assert_eq!(
        ser(&run(&xsl, "<doc/>").unwrap()),
        "<out><tok>This</tok><tok>is</tok><tok>strange</tok><tok>behavior</tok><first>[one]</first></out>\n"
    );
}

#[test]
fn tokenize_and_split_reject_wrong_arity() {
    // strings.c:36-39 / :139-142 — xmlXPathSetArityError; the oracle fails the run with "Invalid
    // number of arguments".
    for body in [
        "str:tokenize()",
        "str:tokenize('a','b','c')",
        "str:split()",
        "str:split('a','b','c')",
    ] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/"><out><xsl:value-of select="{body}"/></out></xsl:template>"#
            ),
            STR,
        );
        assert!(
            run(&xsl, "<doc/>").is_err(),
            "expected a failure for {body}"
        );
    }
}

#[test]
fn function_available_sees_every_m32_exslt_name() {
    // Sets, strings and math register 6 + 8 + 18 = 32 functions and
    // EVERY one of them answers `function-available()`: 27 come from the
    // static `ExtFunction` table (the sets module, the five pure
    // strings functions, the 18 math ones) and the three fragment-builders
    // (tokenize/split/replace) from `CtxtFns`, which only the
    // WHOLE-resolver lookup sees. The end-to-end twin is
    // `own/exslt-registered`, oracle-verified.
    let total = M32_SETS.len() + M32_STRS.len() + M32_MATH.len();
    assert_eq!(
        total, 32,
        "sets.c:258-278 + strings.c:820-845 + math.c:1028-1083"
    );
    let mut checks = String::new();
    for (prefix, names) in [("set", M32_SETS), ("str", M32_STRS), ("math", M32_MATH)] {
        for name in names {
            checks.push_str(&format!(
                "<xsl:value-of select=\"function-available('{prefix}:{name}')\"/>"
            ));
        }
    }
    // An unregistered name in a REGISTERED module stays false (the URI is
    // found, the name is not).
    checks.push_str("<xsl:value-of select=\"function-available('set:nope')\"/>");
    let xsl = sheet_ns(
        &format!("<xsl:template match=\"/\"><out>{checks}</out></xsl:template>"),
        " xmlns:set=\"http://exslt.org/sets\" xmlns:str=\"http://exslt.org/strings\" \
             xmlns:math=\"http://exslt.org/math\"",
    );
    let expected = format!("{}false", "true".repeat(total));
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), expected);
}

#[test]
fn exsl_object_type_of_a_text_child_fragment_is_node_set() {
    // common.c:85-90 — the TEXT-child fragment is handed back as a NODESET,
    // so object-type says "node-set", NOT "RTF" (the tag is gone by then).
    let xsl = sheet_ns(
        r#"  <xsl:variable name="t"><a/></xsl:variable>
  <xsl:template match="/"><out><xsl:value-of select="exsl:object-type(exsl:node-set('fred'))"/><xsl:value-of select="exsl:object-type(exsl:node-set($t))"/><xsl:value-of select="exsl:object-type($t)"/></out></xsl:template>"#,
        EXSL,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:exsl=\"http://exslt.org/common\">node-setnode-setRTF</out>\n"
    );
}

#[test]
fn an_exslt_function_that_writes_the_result_tree_logs_its_bare_lines() {
    // libexslt functions.c:474-480 answers "cannot write to result tree"
    // through `xsltGenericError` — NOT `xsltTransformError` — so there is no
    // context line and no state change.
    //
    // Answers THREE lines before `no result for` — the bare line, then libxml2's `XPath error :
    // Stack usage error` (:481's `goto error` SKIPS the `valuePush` at :479, so the FUNC op's
    // `ctxt->valueNr != frame + 1` check trips, 2.11.9 xpath.c:13197-13199), then the CALLER's own
    // pair. The C's format string puts a COLON after the name (`"{%s}%s: cannot write…"`), where
    // ours had a comma.
    let func = concat!(
        "<?xml version=\"1.0\"?>\n",
        "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\"",
        " xmlns:func=\"http://exslt.org/functions\"",
        " extension-element-prefixes=\"func\">\n",
        "<xsl:template match=\"/\"><out><xsl:value-of select=\"func:w()\"/></out></xsl:template>\n",
        "<func:function name=\"func:w\"><xsl:element name=\"elem\"/>",
        "<func:result select=\"'r'\"/></func:function>\n",
        "</xsl:stylesheet>\n"
    );
    let err = run(func, "<doc/>").unwrap_err();
    assert_eq!(
        reported_text(err),
        "{http://exslt.org/functions}w: cannot write to result tree while executing a function\n\
             XPath error : Stack usage error\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn the_exsl_node_set_arity_prints_the_arity_line() {
    // common.c:19-22 — `xmlXPathSetArityError`, no xsltTransformError.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:value-of select="ex:node-set(1,2)"/></out></xsl:template>"#,
        &format!(
            " xmlns:ex=\"{}\"",
            crate::extensions::EXSLT_COMMON_NAMESPACE
        ),
    );
    assert_eq!(
        reported_text(run(&xsl, "<doc/>").unwrap_err()),
        "XPath error : Invalid number of arguments\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn the_saxon_compile_arity_prints_the_arity_line() {
    // saxon.c:84-87 — `xmlXPathSetArityError`. `line-number` is the
    // exception and its own test below pins the silent road.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:value-of select="s:expression()"/></out></xsl:template>"#,
        &format!(" xmlns:s=\"{}\"", crate::extensions::XSLT_SAXON_NAMESPACE),
    );
    assert_eq!(
        reported_text(run(&xsl, "<doc/>").unwrap_err()),
        "XPath error : Invalid number of arguments\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn the_saxon_line_number_arity_prints_nothing() {
    // saxon.c:263-269 — `xsltTransformError` + `ctxt->error` assigned
    // DIRECTLY (:267), so NO libxml2 table line. Its OWN pair is the whole
    // observable, and it lands BEFORE the site's pair.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:value-of select="s:line-number(//a,1)"/></out></xsl:template>"#,
        &format!(" xmlns:s=\"{}\"", crate::extensions::XSLT_SAXON_NAMESPACE),
    );
    assert_eq!(
        reported_text(run(&xsl, "<doc><a/></doc>").unwrap_err()),
        "runtime error: element value-of\n\
             saxon:line-number() : invalid number of args 2\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn the_dyn_map_node_set_type_prints_the_type_line() {
    // dynamic.c:121 — `xmlXPathPopNodeSet` (2.11.9 xpath.c:2132-2135) raises
    // through `xmlXPathSetTypeError`, so the TYPE line prints. This is the
    // one registered INVALID_TYPE road that is not libxslt's own.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:value-of select="d:map(1,'x')"/></out></xsl:template>"#,
        &format!(
            " xmlns:d=\"{}\"",
            crate::extensions::EXSLT_DYNAMIC_NAMESPACE
        ),
    );
    assert_eq!(
        reported_text(run(&xsl, "<doc/>").unwrap_err()),
        "XPath error : Invalid type\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn the_crypto_arity_prints_the_arity_line() {
    // crypto.c:462-464 — `exsltCryptoPopString` takes ONE or TWO arguments,
    // anything else is `xmlXPathSetArityError`.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:value-of select="c:md5()"/></out></xsl:template>"#,
        &format!(" xmlns:c=\"{}\"", crate::extensions::EXSLT_CRYPTO_NAMESPACE),
    );
    assert_eq!(
        reported_text(run(&xsl, "<doc/>").unwrap_err()),
        "XPath error : Invalid number of arguments\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn expressions_from_text_are_kept_but_not_without_limit() {
    let style =
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"/>"#;
    let style = Stylesheet::compile(crate::parse::parse(style.as_bytes()).unwrap()).unwrap();
    let input = crate::parse::parse(b"<r/>").unwrap();
    let ctx = TransformContext::new(&style, &input).unwrap();
    let first = ctx.compiled_text("a/b").ok().unwrap();
    assert!(Rc::ptr_eq(&first, &ctx.compiled_text("a/b").ok().unwrap()));
    assert!(ctx.compiled_text("1 +").is_err());
    assert!(ctx.compiled_text("1 +").is_err(), "reported each time");
    for i in 0..1000 {
        ctx.compiled_text(&i.to_string()).ok().unwrap();
    }
    assert!(ctx.compiled_texts.borrow().len() <= 256);
}
