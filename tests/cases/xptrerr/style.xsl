<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- the XPointer cascade's stderr lines. Every shape below still SUCCEEDS (rc 0) with an empty node-set,
     because libxml2 raises the error on the XPointer context and xmlXPtrEval nulls the result
     (xpointer-2.11.9.c:1408-1411), so stdout alone cannot see the difference. Checked with the difftest
     messages mode. -->
<!-- (a) an UNTERMINATED part: XPTR_SYNTAX_ERROR raised at the fragment's END,
     so int1 equals strlen(str1) and the dump block never fires (:999-1003). -->
<a><xsl:value-of select="count(document('input.xml#xpointer(/root/a[1]'))"/></a>
<!-- (b) the same shape through the `element()` scheme (:1036-1041). -->
<b><xsl:value-of select="count(document('input.xml#element(1)'))"/></b>
<!-- (c) the `xmlns()` scheme with no equals sign (:1064-1071). -->
<c><xsl:value-of select="count(document('input.xml#xmlns(t:p=urn:t)'))"/></c>
<!-- (d) an UNKNOWN scheme: xmlXPtrErr on the `parser ` channel, and the cascade
     continues past it (:1081-1082); no dump block, ever (:430 is XPath-only). -->
<d><xsl:value-of select="count(document('input.xml#foo(x)'))"/></d>
<!-- (e) TWO unknown schemes print TWO lines: xmlXPtrErr has no
     report-only-the-first-error guard in 2.11.9, and the cascade resets
     ctxt->error at the top of every part. -->
<e><xsl:value-of select="count(document('input.xml#foo(x)%20bar(y)'))"/></e>
<!-- (f) a ChildSeq that does not start at /1 (:1194-1195), still `parser `. -->
<f><xsl:value-of select="count(document('input.xml#/2'))"/></f>
<!-- (g) trailing text after a BARE NAME: XPATH_EXPR_ERROR mid-fragment, so the
     dump block DOES fire (:1273-1274, the expression line and a caret). -->
<g><xsl:value-of select="count(document('input.xml#a1%20junk'))"/></g>
<!-- (h) the control: a well-formed fragment prints NOTHING at all. -->
<h><xsl:value-of select="count(document('input.xml#xpointer(/root/a/@n)'))"/></h>
</out>
</xsl:template>
</xsl:stylesheet>