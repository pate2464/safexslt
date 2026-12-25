<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- the STREAM road must still COMPILE a later body.

     `xmlXPtrEvalXPtrPart` hands every `xpointer()` body to `xmlXPathEvalExpr`
     (xpath-2.11.9.c:14394-14432). When an EARLIER part stream-compiles,
     `comp->stream` is set, so `xmlXPathRunEval` (:13881-13913) re-runs that
     earlier pattern and the later body is never evaluated — but the body is
     COMPILED first: `xmlXPathTryStreamCompile` rejects it, `xmlXPathCompileExpr`
     runs, and a failure raises its block through `xmlXPathErr` before
     `CHECK_ERROR` (:14416) returns. `ctxt->error` is then non-OK, so the cascade
     stops at xpointer-2.11.9.c:1126-1128.

     Our `eval_part` answered `Outcome::Continue` without looking at the body at all, so it printed NO block —
     and, worse, a THIRD part that would have won still ran. Rows a/b below are the NON-VACUOUS witness: the
     judge answers 0, we answered 2 before the fix. -->

<!-- a, b: a stream part, a body that fails to COMPILE, then a part that WOULD
     win. The compile failure must STOP the cascade, so the count is 0. -->
<a><xsl:value-of select="count(document('target.xml#xpointer(//nope)xpointer(1+)xpointer(//p)'))"/></a>
<b><xsl:value-of select="count(document('target.xml#xpointer(//nope)xpointer(())xpointer(//p)'))"/></b>

<!-- c, d: the same broken middle part with an unknown scheme in front — the
     unsupported-scheme line comes FIRST, the compile block SECOND. -->
<c><xsl:value-of select="count(document('target.xml#foo(bar)xpointer(//nope)xpointer(a[1)xpointer(//p)'))"/></c>
<d><xsl:value-of select="count(document('target.xml#bogus(1)xpointer(//nope)xpointer(1..2)xpointer(//p)'))"/></d>

<!-- e: two-part shapes — the block, and nothing else. -->
<e><xsl:value-of select="count(document('target.xml#xpointer(//nope)xpointer(1+)'))"/></e>
<f><xsl:value-of select="count(document('target.xml#xpointer(//nope)xpointer(1..2)'))"/></f>

<!-- g, h: CONTROLS. A body that COMPILES on the stream road is swallowed by the
     re-run and raises NOTHING, so the count stays 0 (row g) or wins (row h). -->
<g><xsl:value-of select="count(document('target.xml#xpointer(//nope)xpointer(//p[1])'))"/></g>
<h><xsl:value-of select="count(document('target.xml#xpointer(//nope)xpointer(//p)'))"/></h>

<!-- i, j: bodies that fail at EVAL time on the stream road are never evaluated, so they raise nothing either. -->
<i><xsl:value-of select="count(document('target.xml#xpointer(//nope)xpointer(//u:p)'))"/></i>
<j><xsl:value-of select="count(document('target.xml#xpointer(//nope)xpointer(nosuchfn())'))"/></j>

<!-- k: no stream part at all — the normal road, which already printed the block. -->
<k><xsl:value-of select="count(document('target.xml#xpointer(//a[1])xpointer(1+)'))"/></k>
</out>
</xsl:template>
</xsl:stylesheet>