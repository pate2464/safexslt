"""What a Python program sees of errors and messages in lxml: the entries of `error_log` and the exception. hosts.py runs
every case on the real library and on ours and compares the output.

  lxml_errors.py             the names of the cases
  lxml_errors.py <case>      run one
"""
import os
import sys
import tempfile

from lxml import etree

HEAD = ('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:e="http://exslt.org/common" xmlns:s="http://exslt.org/strings"\n'
        '  xmlns:d="http://exslt.org/dynamic" xmlns:re="http://exslt.org/regular-expressions" xmlns:m="http://exslt.org/math" xmlns:p="urn:python" xmlns:q="urn:q" extension-element-prefixes="e">\n')
INPUT = '<r a="1">\n <x>one</x>\n <x>two</x>\n</r>'


def body(text: str) -> str:
    return HEAD + '<xsl:template match="/">\n <o>\n  ' + text + "\n </o>\n</xsl:template>\n</xsl:stylesheet>"


def top(text: str) -> str:
    return HEAD + text + '\n<xsl:template match="/"><o/></xsl:template>\n</xsl:stylesheet>'


SHEETS = {
    # the stylesheet is refused, or only warned about
    "root": "<nothing/>", "no-version": '<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/"/></xsl:stylesheet>',
    "version-2": HEAD.replace('version="1.0"', 'version="2.0"') + '<xsl:template match="/"><o/></xsl:template></xsl:stylesheet>',
    "literal-root": "<html><body/></html>", "unknown-instruction": body("<xsl:foo/>"), "unknown-top": top("<xsl:foo/>"), "text-top": top("text"),
    "value-of-no-select": body("<xsl:value-of/>"), "bad-select": body('<xsl:value-of select="1 +"/>'), "bad-select-2": body('<xsl:value-of select="a["/>\n<xsl:copy-of select="$"/>'),
    "bad-test": body('<xsl:if test="(">x</xsl:if>'), "bad-match": top('<xsl:template match="a["/>'), "bad-avt": body('<a b="{1 +}"/>'), "open-avt": body('<a b="{x"/>'),
    "bad-param": top('<xsl:param name="p" select="1 1"/>'), "param-no-name": top("<xsl:param/>"), "param-twice": top('<xsl:param name="p"/>\n<xsl:param name="p"/>'),
    "template-twice": top('<xsl:template name="t"/>\n<xsl:template name="t"/>'), "template-empty": top("<xsl:template/>"),
    "misplaced-param": body('<a/><xsl:param name="p"/>'), "misplaced-sort": body('<xsl:sort select="x"/>'), "when-alone": body('<xsl:when test="1"/>'),
    "choose-empty": body("<xsl:choose/>"), "for-each-no-select": body("<xsl:for-each/>"), "import-late": top('<xsl:template name="t"/><xsl:import href="x.xsl"/>'),
    "include-missing": top('<xsl:include href="missing.xsl"/>'), "import-missing": top('<xsl:import href="missing.xsl"/>'), "include-no-href": top("<xsl:include/>"),
    "include-broken": top('<xsl:include href="broken.xsl"/>'), "include-bad-expression": top('<xsl:include href="expression.xsl"/>'), "include-self": top('<xsl:include href="self.xsl"/>'),
    "exclude-unbound": HEAD.replace(">\n", ' exclude-result-prefixes="zz">\n') + '<xsl:template match="/"><o/></xsl:template></xsl:stylesheet>',
    "set-unknown": body('<a xsl:use-attribute-sets="none"/>'), "set-loop": top('<xsl:attribute-set name="a" use-attribute-sets="a"/>'),  # one set: with two, libxslt picks one by chance
    "output-method": top('<xsl:output method="odd"/>'), "output-indent": top('<xsl:output indent="maybe"/>'), "key-incomplete": top('<xsl:key name="k" match="x"/>'),
    "key-bad": top('<xsl:key name="k" match="x" use="("/>'), "decimal-twice": top('<xsl:decimal-format/><xsl:decimal-format/>'), "strip-empty": top("<xsl:strip-space/>"),
    "alias": top('<xsl:namespace-alias stylesheet-prefix="zz" result-prefix="q"/>'), "text-child": body("<xsl:text><a/></xsl:text>"), "mode-unbound": body('<xsl:apply-templates mode="zz:m"/>'),
    "several": body('<xsl:value-of/>\n<xsl:foo/>\n<xsl:if/>\n<xsl:copy-of select="("/>'), "call-no-name": body("<xsl:call-template/>"),
    # the run fails, warns or says something
    "message": body("<xsl:message>hello</xsl:message>"), "message-xml": body('<xsl:message>a<b c="1">d</b>&#233;</xsl:message>'), "message-empty": body("<xsl:message/>"),
    "message-lines": body("<xsl:message>one\ntwo\n</xsl:message><xsl:message>three</xsl:message>"), "message-stop": body('<xsl:message terminate="yes">stop</xsl:message>'),
    "message-each": body('<xsl:for-each select="//x"><xsl:message><xsl:value-of select="."/></xsl:message></xsl:for-each>'), "message-odd": body('<xsl:message terminate="perhaps">x</xsl:message>'),
    "message-then-error": body('<xsl:message>first</xsl:message><xsl:value-of select="$none"/><xsl:message>last</xsl:message>'),
    "message-long": body("<xsl:message>" + "0123456789" * 700 + "</xsl:message>"),
    "variable": body('<xsl:value-of select="$none"/>'), "variable-avt": body('<a b="{$none}"/>'), "variable-test": body('<xsl:if test="$none">x</xsl:if>'),
    "variable-for-each": body('<xsl:for-each select="$none"/>'), "variable-copy": body('<xsl:copy-of select="$none"/>'), "variable-with-param": body('<xsl:apply-templates><xsl:with-param name="z" select="$none"/></xsl:apply-templates>'),
    "variable-global": top('<xsl:variable name="v" select="$none"/>'), "variable-global-used": top('<xsl:variable name="v" select="$none"/>').replace("<o/>", '<o><xsl:value-of select="$v"/></o>'),
    "variable-loop": top('<xsl:variable name="v" select="$w"/><xsl:variable name="w" select="$v"/>'), "variable-twice": body('<xsl:variable name="v" select="1"/><xsl:variable name="v" select="2"/>'),
    "function": body('<xsl:value-of select="nothing()"/>'), "function-prefix": body('<xsl:value-of select="q:nothing()"/>'), "function-unbound": body('<xsl:value-of select="zz:nothing()"/>'),
    "arguments": body('<xsl:value-of select="concat(1)"/>'), "arguments-many": body('<xsl:value-of select="string-length(1,2)"/>'), "not-a-node-set": body('<xsl:value-of select="count(1)"/>'),
    "path-of-number": body('<xsl:value-of select="(1)/a"/>'), "call-missing": body('<xsl:call-template name="none"/>'), "recursion": HEAD + '<xsl:template match="/"><xsl:call-template name="t"/></xsl:template><xsl:template name="t"><xsl:call-template name="t"/></xsl:template></xsl:stylesheet>',
    "element-name": body('<xsl:element name="1a"/>'), "element-prefix": body('<xsl:element name="zz:a"/>'), "attribute-name": body('<xsl:attribute name="1a"/>'), "attribute-late": body('<a>t<xsl:attribute name="b">1</xsl:attribute></a>'),
    "attribute-xmlns": body('<a><xsl:attribute name="xmlns">1</xsl:attribute></a>'), "pi-name": body('<xsl:processing-instruction name="xml"/>'), "comment": body("<xsl:comment>a--b</xsl:comment>"),
    "extension-element": body("<e:none/>"), "document-missing": body('<xsl:copy-of select="document(\'missing.xml\')"/>'), "document-broken": body('<xsl:copy-of select="document(\'broken.xsl\')"/>'),
    "document-arguments": body('<xsl:value-of select="document()"/>'), "key-unknown": body('<xsl:value-of select="key(\'none\', 1)"/>'), "key-arguments": body('<xsl:value-of select="key(1)"/>'),
    "format-unknown": body('<xsl:value-of select="format-number(1, \'0\', \'none\')"/>'), "format-odd": body('<xsl:value-of select="format-number(1, \'0;0;0\')"/>'), "generate-id": body('<xsl:value-of select="generate-id(1)"/>'),
    "system-property": body('<xsl:value-of select="system-property(1, 2)"/>'), "sort-order": body('<xsl:for-each select="//x"><xsl:sort order="odd"/><y/></xsl:for-each>'), "sort-type": body('<xsl:for-each select="//x"><xsl:sort data-type="odd"/><y/></xsl:for-each>'),
    "number-format": body('<xsl:number value="\'x\'"/>'), "tokenize": body('<xsl:value-of select="s:tokenize()"/>'), "node-set": body('<xsl:value-of select="e:node-set()"/>'), "evaluate": body('<xsl:value-of select="d:evaluate(\'1 +\')"/>'),
    "math": body('<xsl:value-of select="m:max()"/>'), "regexp": body('<xsl:value-of select="re:test(\'a\', \'(\')"/>'), "document-write": body('<e:document href="nowhere/x.xml"><a/></e:document>'),
    "python-raises": body('<xsl:value-of select="p:raises()"/>'), "python-result": body('<xsl:value-of select="p:odd()"/>'), "python-unknown": body('<xsl:value-of select="p:none()"/>'),
    "ambiguous": top('<xsl:template match="x"/><xsl:template match="x"/>').replace("<o/>", "<o><xsl:apply-templates select='//x'/></o>"),
}
OPTIONS = {"param-unknown": {"none": "1"}, "param-bad": {"p": "1 +"}, "param-variable": {"p": "$none"}, "param-function": {"p": "nothing()"}}
FILES = {"broken.xsl": "<a>\n <b>\n</a>", "expression.xsl": HEAD + '\n\n<xsl:template name="i"><xsl:value-of select="1 +"/></xsl:template></xsl:stylesheet>', "self.xsl": HEAD + '<xsl:include href="self.xsl"/></xsl:stylesheet>'}


def raises(_):
    raise ValueError("from Python")


def show(label: str, log) -> None:
    print(f"{label}: {len(log)}")
    for x in log:
        print("  ", x.domain_name, x.type_name, x.level_name, x.line, x.column, os.path.basename(x.filename or ""), repr(x.message))


def attempt(label: str, f):
    try:
        res = f()
        print(f"{label}: fine")
        return res
    except Exception as e:
        print(f"{label}: {type(e).__module__}.{type(e).__name__}: {e}")
        if isinstance(e, etree.LxmlError):
            show("  its log", e.error_log)
    return None


def run(sheet, source, options) -> None:
    xslt = attempt("stylesheet", lambda: etree.XSLT(sheet, extensions={("urn:python", "raises"): raises, ("urn:python", "odd"): lambda _: object()}))
    if xslt is None:
        return
    show("log of the stylesheet", xslt.error_log)
    for i in (1, 2):
        res = attempt(f"run {i}", lambda: xslt(source, **options))
        show("log", xslt.error_log)
        if res is not None:
            print(repr(attempt("text", lambda: str(res))))


names = list(SHEETS) + list(OPTIONS)
if len(sys.argv) < 2:
    print(*names, *(f"{n}@file" for n in names), sep="\n")
    sys.exit()
name, _, how = sys.argv[1].partition("@")
os.chdir(tempfile.mkdtemp())
for file, content in FILES.items():
    with open(file, "w", encoding="utf-8") as f:
        f.write(content)
text = SHEETS.get(name) or top('<xsl:param name="p"/>').replace("<o/>", '<o><xsl:value-of select="$p"/></o>')
if how:  # from files, so there are names
    for file, content in (("style.xsl", text), ("in.xml", INPUT)):
        with open(file, "w", encoding="utf-8") as f:
            f.write(content)
    run(etree.parse("style.xsl"), etree.parse("in.xml"), OPTIONS.get(name, {}))
else:
    run(etree.XML(text), etree.XML(INPUT), OPTIONS.get(name, {}))
