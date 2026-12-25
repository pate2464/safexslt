<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- document() whose URI IS the INPUT document's own URL. xsltLoadDocument reuses the input tree
     (ctxt->docList is seeded with it, transform.c:689), so the XPointer fragment must be evaluated over the
     INPUT: the one tree that lives outside the fragments arena. Without the PRIMARY_DOC dispatch, (0 - 1)
     wrapped to usize::MAX, the slot lookup missed and every body answered 0 where the judge selects. -->
<a><xsl:value-of select="count(document('input.xml#xpointer(/root/a/@n)'))"/></a>
<b><xsl:value-of select="count(document('input.xml#xpointer(/root/*)'))"/></b>
<c><xsl:value-of select="count(document('input.xml#xpointer(//a)'))"/></c>
<d><xsl:value-of select="count(document('input.xml#xpointer(/root/a/text())'))"/></d>
<e><xsl:value-of select="count(document('input.xml#xpointer(/root/@n)'))"/></e>
<f><xsl:value-of select="count(document('input.xml#xpointer(/root/a)'))"/></f>
<!-- The selected handles carry PRIMARY_DOC, so copy-of and a following step
     resolve them through the input tree's own dispatch. -->
<g><xsl:copy-of select="document('input.xml#xpointer(/root/a)')"/></g>
<h><xsl:copy-of select="document('input.xml#xpointer(/root/a/@n)')"/></h>
<i><xsl:for-each select="document('input.xml#xpointer(/root/a)')"><xsl:value-of select="@n"/></xsl:for-each></i>
</out>
</xsl:template>
</xsl:stylesheet>