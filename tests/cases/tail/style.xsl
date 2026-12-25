<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- the two TAIL lines of `xmlXPtrEval` (xpath.c:1372-1407), which depend on the TYPES of the values a failed
     call left on the XPath value stack.

     Both tail lines are `parser error :` channel lines with no dump block, because error.c:430-442 is the
     XPath-only part. -->

<!-- a/b/c: SCALAR arguments. The top is a number, so tail1 fires, and the drain
     counts every item, so tail2 fires too: three lines each. c is a NESTED
     failing call: the INNER record must survive the outer level and not be
     rebuilt, so the pushed list is still the two scalars. -->
<a><xsl:value-of select="count(document('target.xml#xpointer(last(1,2))'))"/></a>
<b><xsl:value-of select="count(document('target.xml#xpointer(count(1))'))"/></b>
<c><xsl:value-of select="count(document('target.xml#xpointer(last(last(1,2)))'))"/></c>

<!-- d: NODE-SETS on top. tail1 does NOT fire; one item is popped by the else
     branch and the other is a node-set, so tail2 fires: two lines.
     e: the ONLY item is the document node, so the pop eats it and nothing is
     left to count: NEITHER tail line, one line (the raise only).
     f: an unknown function with ONE node-set argument, same shape as e: one
     line, even though the raise code differs. -->
<d><xsl:value-of select="count(document('target.xml#xpointer(count(//a,//b))'))"/></d>
<e><xsl:value-of select="count(document('target.xml#xpointer(last(/))'))"/></e>
<f><xsl:value-of select="count(document('target.xml#xpointer(nosuchfn(//a))'))"/></f>

<!-- g: the STEP road (`//a[pred]`). `xmlXPathNodeCollectAndTest`'s `error:`
     label (xpath.c:12500-12531) ALWAYS pushes the (possibly EMPTY) result set,
     so the top is a node-set: tail1 is out, the pop eats it, and the
     predicate's own scalar argument is left over, so tail2 fires: two lines.
     h: the FILTER road (`(expr)[pred]`), :13329-13341 pushes the TARGET back on
     top unconditionally, so the shape is the same as g. -->
<g><xsl:value-of select="count(document('target.xml#xpointer(//a[last(1)])'))"/></g>
<h><xsl:value-of select="count(document('target.xml#xpointer((//a)[last(1)])'))"/></h>

<!-- i/j/k: CONTROLS, valid bodies, so NO stderr line at all. They keep the case
     non-vacuous under the difftest messages flag: a spurious tail line printed
     here would show up as a stderr difference. -->
<i><xsl:value-of select="count(document('target.xml#xpointer(//a[1])'))"/></i>
<j><xsl:value-of select="count(document('target.xml#xpointer(//a[last()])'))"/></j>
<k><xsl:value-of select="count(document('target.xml#xpointer(string-length(/root/a))'))"/></k>
</out>
</xsl:template>
</xsl:stylesheet>
