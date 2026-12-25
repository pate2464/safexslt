<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- the EVAL-half raise lines that need NO value-stack model. `CHECK_ARITY` / `CHECK_TYPE` / `XP_ERROR0` all
     raise through `xmlXPathErr` (xpathInternals.h:256-266, :275-292), so the line is the fixed message-table
     entry (xpath.c:616-617) — and at EVAL time `int1 == strlen(str1)`, so error.c:430-442's dump block stays
     OFF.

     Every body below is a shape whose leftover value stack is EMPTY or holds only the document node, so
     libxml2 prints the raise line and NEITHER of `xmlXPtrEval`'s two `parser error :` tail lines
     (:1372-1407). -->

<!-- XPATH_INVALID_ARITY with ZERO arguments: nothing was pushed, so the stack
     is empty and neither tail line fires (:1384-1402 finds nothing). NOTE that
     `last()` is NOT one of them: CHECK_ARITY(0) means EXACTLY zero arguments,
     so the valid `last()` raises nothing — it is this group's control. -->
<a><xsl:value-of select="count(document('target.xml#xpointer(last())'))"/></a>
<b><xsl:value-of select="count(document('target.xml#xpointer(not())'))"/></b>
<c><xsl:value-of select="count(document('target.xml#xpointer(concat())'))"/></c>
<d><xsl:value-of select="count(document('target.xml#xpointer(count())'))"/></d>

<!-- The same raise from INSIDE a predicate: the cascade still stops at
     :1126-1128 and the stack is still empty. -->
<e><xsl:value-of select="count(document('target.xml#xpointer(/root/a[not()])'))"/></e>

<!-- ONE argument pushed, but it IS a node-set holding the DOCUMENT node: the
     top is XPATH_NODESET so tail1 does not fire, and the `else` branch's
     valuePop (:1381) removes it before the drain loop counts — so tail2 does
     not fire either. ONE line. -->
<f><xsl:value-of select="count(document('target.xml#xpointer(last(/))'))"/></f>

<!-- Controls: no raise at all, so NO stderr line. They make the case
     non-vacuous: a spurious line here would show up under the messages flag. -->
<g><xsl:value-of select="count(document('target.xml#xpointer(string-length(/root/a))'))"/></g>
<h><xsl:value-of select="count(document('target.xml#xpointer(local-name(//a))'))"/></h>
</out>
</xsl:template>
</xsl:stylesheet>