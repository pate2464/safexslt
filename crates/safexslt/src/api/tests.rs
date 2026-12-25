use super::*;

fn sheet(body: &str) -> Vec<u8> {
    format!(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:exsl="http://exslt.org/common" extension-element-prefixes="exsl"><xsl:output omit-xml-declaration="yes"/>{body}</xsl:stylesheet>"#
    )
    .into_bytes()
}

fn compile(body: &str) -> Xslt {
    Compiler::new().compile(&sheet(body)).unwrap()
}

fn text(output: &Output) -> &str {
    std::str::from_utf8(output.bytes()).unwrap()
}

#[test]
fn the_types_can_be_shared_between_threads() {
    fn shareable<T: Send + Sync + fmt::Debug>() {}
    shareable::<Compiler>();
    shareable::<Xslt>();
    shareable::<Run>();
    shareable::<Output>();
    shareable::<Failure>();
}

#[test]
fn one_stylesheet_runs_in_many_threads() {
    let style =
        compile(r#"<xsl:template match="/"><r><xsl:value-of select="n * 2"/></r></xsl:template>"#);
    std::thread::scope(|scope| {
        for n in 0..8 {
            let style = style.clone();
            scope.spawn(move || {
                let output = style.run().transform(format!("<n>{n}</n>").as_bytes());
                // The path of the root is its child, so `n` is the document element.
                assert_eq!(text(&output.unwrap()), format!("<r>{}</r>\n", n * 2));
            });
        }
    });
}

#[test]
fn string_parameters_are_not_expressions() {
    let style = compile(
        r#"<xsl:param name="a"/><xsl:param name="b"/><xsl:template match="/"><r a="{$a}" b="{$b}"/></xsl:template>"#,
    );
    let run = style
        .run()
        .string_param("a", r#"1+1'""#)
        .xpath_param("b", "1+1");
    assert_eq!(
        text(&run.transform(b"<x/>").unwrap()),
        "<r a=\"1+1'&quot;\" b=\"2\"/>\n"
    );
}

#[test]
fn messages_and_warnings_are_answered() {
    let style = compile(
        r#"<xsl:template match="/"><xsl:message>one</xsl:message><xsl:message>two</xsl:message><r/></xsl:template>"#,
    );
    assert_eq!(style.warnings(), "");
    assert_eq!(
        style.run().transform(b"<x/>").unwrap().messages(),
        "one\ntwo\n"
    );

    let style = compile(
        r#"<xsl:template match="/"><r><xsl:copy-of select="document('no.xml')"/></r></xsl:template>"#,
    );
    let output = style.run().transform(b"<x/>").unwrap();
    assert!(output.messages().contains("\"no.xml\""), "{output:?}");
}

#[test]
fn failures_say_where_they_come_from() {
    let kind = |body: &str| Compiler::new().compile(&sheet(body)).unwrap_err().kind();
    assert_eq!(kind("<oops>"), FailureKind::StylesheetSyntax);
    assert_eq!(
        kind(r#"<xsl:template match="/"><xsl:value-of select="1 +"/></xsl:template>"#),
        FailureKind::Stylesheet
    );
    assert_eq!(
        kind(r#"<xsl:import href="no-such.xsl"/>"#),
        FailureKind::Stylesheet
    );

    let style = compile(
        r#"<xsl:template match="/"><xsl:message terminate="yes">enough</xsl:message></xsl:template>"#,
    );
    let failure = style.run().transform(b"<x/>").unwrap_err();
    assert_eq!(failure.kind(), FailureKind::Stopped);
    assert_eq!(failure.messages(), "enough\n");
    assert_eq!(
        failure.to_string(),
        "the transformation was stopped: enough"
    );

    let failure = style.run().base("in.xml").transform(b"<x>").unwrap_err();
    assert_eq!(failure.kind(), FailureKind::Input);
    assert!(
        failure.messages().starts_with("in.xml:1: parser error : "),
        "{failure}"
    );

    let style =
        compile(r#"<xsl:template match="/" name="t"><xsl:call-template name="t"/></xsl:template>"#);
    let failure = style.run().max_depth(20).transform(b"<x/>").unwrap_err();
    assert!(
        matches!(failure.kind(), FailureKind::Run | FailureKind::Stopped),
        "{failure:?}"
    );
    assert!(failure.messages().contains("depth"), "{failure}");

    let failure = Compiler::new().compile_file("no/such.xsl").unwrap_err();
    assert_eq!(failure.kind(), FailureKind::File);
    assert!(failure.to_string().contains("such.xsl"), "{failure}");
}

#[test]
fn a_loader_replaces_the_disk() {
    let dir = std::env::temp_dir().join(format!("safexslt-api-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("secret.xml"), "<s>secret</s>").unwrap();
    let base = format!("{}/main.xsl", dir.display()).replace('\\', "/");
    let body = r#"<xsl:template match="/"><r><xsl:value-of select="document('secret.xml')"/><xsl:value-of select="."/></r></xsl:template>"#;
    let input = br#"<!DOCTYPE x [<!ENTITY e SYSTEM "secret.xml">]><x>&e;</x>"#;

    let compiler = Compiler::new().base(&base);
    let style = compiler.compile(&sheet(body)).unwrap();
    let output = style.run().base(&base).transform(input).unwrap();
    assert_eq!(text(&output), "<r>secretsecret</r>\n");

    let style = compiler.loader(|_| None).compile(&sheet(body)).unwrap();
    match style.run().base(&base).transform(input) {
        Ok(output) => assert_eq!(text(&output), "<r/>\n"),
        Err(failure) => assert!(failure.messages().contains("secret.xml"), "{failure}"),
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn result_documents_are_refused_or_collected() {
    let body = r#"<xsl:template match="/"><r/><exsl:document href="api-no-dir/a%20b.xml"><one/></exsl:document><exsl:document href="c.txt" method="text">x</exsl:document><exsl:document href="c.txt" method="text">y</exsl:document><exsl:document href="-" method="text">z</exsl:document></xsl:template>"#;
    let style = compile(body);
    let failure = style.run().transform(b"<x/>").unwrap_err();
    assert_eq!(failure.kind(), FailureKind::Run);
    assert!(failure.messages().contains("refused"), "{failure}");

    let output = style
        .run()
        .documents(Documents::Collect)
        .transform(b"<x/>")
        .unwrap();
    assert_eq!(text(&output), "<r/>\n");
    let documents: Vec<_> = output
        .documents()
        .iter()
        .map(|d| (d.name(), std::str::from_utf8(d.bytes()).unwrap()))
        .collect();
    assert_eq!(
        documents,
        [
            ("api-no-dir/a b.xml", "<?xml version=\"1.0\"?>\n<one/>\n"),
            ("c.txt", "y"),
            ("-", "z")
        ]
    );
    for name in ["api-no-dir", "c.txt", "-"] {
        assert!(!Path::new(name).exists(), "{name}");
    }
}

#[test]
fn an_appended_document_is_collected_too() {
    let style = compile(
        r#"<xsl:template match="/"><exsl:document href="a" method="text">1</exsl:document><exsl:document href="a" method="text" append="yes">2</exsl:document><r/></xsl:template>"#,
    );
    let output = style
        .run()
        .documents(Documents::Collect)
        .transform(b"<x/>")
        .unwrap();
    assert_eq!(output.documents().len(), 1);
    assert_eq!(output.documents()[0].bytes(), b"12");
    assert!(!Path::new("a").exists());
}

#[test]
fn the_input_can_be_html_or_in_a_given_encoding() {
    let style = compile(
        r#"<xsl:template match="/"><r><xsl:value-of select="//p[2]|/x"/></r></xsl:template>"#,
    );
    let output = style.run().html(true).transform(b"<p>a<p>b").unwrap();
    assert_eq!(text(&output), "<r>b</r>\n");
    let output = style
        .run()
        .encoding("ISO-8859-1")
        .transform(b"<x>\xe9</x>")
        .unwrap();
    assert_eq!(text(&output), "<r>é</r>\n");
}

#[test]
fn the_output_settings_can_be_asked_for() {
    let style = Compiler::new()
        .compile(
            br#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:output method="html" encoding="UTF-8" media-type="text/x"/></xsl:stylesheet>"#,
        )
        .unwrap();
    assert_eq!(style.method(), Some("html"));
    assert_eq!(style.encoding(), Some("UTF-8"));
    assert_eq!(style.media_type(), Some("text/x"));
}

/// The mode of the thread that the engine works on is seen by the loader, which the engine calls there.
#[test]
fn runs_in_different_modes_at_the_same_time_keep_their_own() {
    use std::sync::{Arc, Barrier, Mutex};
    let both = Arc::new(Barrier::new(2));
    let modes_of = |mode: Mode| {
        let (seen, both) = (Arc::new(Mutex::new(Vec::new())), Arc::clone(&both));
        let kept = Arc::clone(&seen);
        let style = Compiler::new()
            .mode(mode)
            .loader(move |_| {
                both.wait();
                kept.lock().unwrap().push(Mode::current());
                both.wait();
                Some(b"<d/>".to_vec())
            })
            .compile(
                br#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/"><xsl:copy-of select="document('a')|document('b')"/></xsl:template></xsl:stylesheet>"#,
            )
            .unwrap();
        move || {
            style.run().transform(b"<x/>").unwrap();
            assert_eq!(Mode::current(), Mode::Exact);
            seen.lock().unwrap().clone()
        }
    };
    let (exact, fixed) = (modes_of(Mode::Exact), modes_of(Mode::Fixed));
    let (exact, fixed) = std::thread::scope(|scope| {
        let (exact, fixed) = (scope.spawn(exact), scope.spawn(fixed));
        (exact.join().unwrap(), fixed.join().unwrap())
    });
    assert_eq!(exact, [Mode::Exact; 2]);
    assert_eq!(fixed, [Mode::Fixed; 2]);
}
