<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- A ChildSeq starts from the DOCUMENT node (xpointer-2.11.9.c:1254-1256). -->
<a><xsl:copy-of select="document('target.xml#/1/1/1')"/></a>
<b><xsl:copy-of select="document('target.xml#/1/2')"/></b>
<!-- CHILDSEQ_START (:1191-1195): a document-child sequence must START at /1,
     otherwise xmlXPtrErr sets ctxt->error and xmlXPtrEval nulls the result
     (:1408-1411) even though index 1 was selected. -->
<c><xsl:value-of select="count(document('target.xml#/01'))"/></c>
<!-- A sequence that starts with /1 carries no warning, so a later /01 is fine. -->
<d><xsl:copy-of select="document('target.xml#/1/01/1')"/></d>
<!-- A trailing slash is index 0 -> an EMPTY node-set (:901). -->
<e><xsl:value-of select="count(document('target.xml#/1/'))"/></e>
<!-- Past the end of the child list -> NULL (:909-910). -->
<f><xsl:value-of select="count(document('target.xml#/1/1/4'))"/></f>
</out>
</xsl:template>
</xsl:stylesheet>