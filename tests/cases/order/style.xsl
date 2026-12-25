<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- the ORDER of a cascade part's COMPILE block.

     xmlXPtrEvalXPtrPart hands a body to xmlXPathEvalExpr (xpath-2.11.9.c:
     14394-14432); when xmlXPathTryStreamCompile rejects it the compiler runs and
     raises its block through xmlXPathErr, the SAME handler the cascade's own
     sites use. Both halves therefore belong to ONE stderr stream, in part order.

     Our compile arm used to print its block on the spot while the other nine raises waited for the caller, so
     a fragment whose FIRST part raises a line that does NOT stop the cascade (an unknown scheme) printed our
     block BEFORE `parser error : unsupported scheme`, the reverse of the judge.

     NOTE: the difftest scores stdout only, and these fragments answer the same
     count either way, so this case is a VACUOUS witness for the scored check:
     the stderr witness is the harness's messages mode. -->

<!-- a, b, c: an unknown scheme FIRST, then bodies that fail to COMPILE. The
     block must come SECOND, after the unsupported-scheme line. `1+` stops on
     the body's NUL so the dump block is off; `()` and `1..2` carry the
     expression and caret lines. -->
<a><xsl:value-of select="count(document('target.xml#foo(bar)xpointer(1+)'))"/></a>
<b><xsl:value-of select="count(document('target.xml#foo(bar)xpointer($)'))"/></b>
<c><xsl:value-of select="count(document('target.xml#foo(bar)xpointer(())'))"/></c>
<d><xsl:value-of select="count(document('target.xml#foo(bar)xpointer(1..2)'))"/></d>

<!-- e: TWO unknown schemes before the compile failure — both lines first. -->
<e><xsl:value-of select="count(document('target.xml#bogus(1)nope(2)xpointer(1+)'))"/></e>

<!-- f: a control part that neither wins nor stops (a scalar), then the failure.
     g: an `xmlns()` part, which raises nothing, then the failure. -->
<f><xsl:value-of select="count(document('target.xml#xpointer(count(//a))xpointer(1+)'))"/></f>
<g><xsl:value-of select="count(document('target.xml#xmlns(t=urn:t)xpointer(1+)'))"/></g>

<!-- h, i: controls. A block on its own (h) and a part that fails at EVAL time
     rather than at compile (i), which already travelled through the sink. -->
<h><xsl:value-of select="count(document('target.xml#xpointer(1..2)'))"/></h>
<i><xsl:value-of select="count(document('target.xml#foo(bar)xpointer(last(1,2))'))"/></i>
</out>
</xsl:template>
</xsl:stylesheet>