<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- xsltLoadDocument runs BEFORE the fragment is evaluated (functions.c:118), so the fragment is never
     reached when the load fails. The oracle's stand-in is one EMPTY document node, so this shape (copy-of, no
     count/boolean) agrees on both sides: <out/>. -->
<xsl:copy-of select="document('no-such-file.xml#xpointer(//p[1])')"/>
</out>
</xsl:template>
</xsl:stylesheet>