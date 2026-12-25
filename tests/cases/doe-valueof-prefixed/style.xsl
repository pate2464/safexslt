<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- Probe P2: xsltGetCNsProp(style, inst, ..., XSLT_NAMESPACE) also matches a
     PREFIXED disable-output-escaping on value-of (preproc.c:1227-1239). -->
<xsl:template match="/">
  <out><xsl:value-of select="'&lt;'" xsl:disable-output-escaping="yes"/></out>
</xsl:template>

</xsl:stylesheet>