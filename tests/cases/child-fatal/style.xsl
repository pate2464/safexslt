<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- xslt.c:1527-1529: any remaining child is xsltParseContentError ->
       style->errors++ -> the load FAILS (probes B7d/E4/E5). Both sides must
       reject the stylesheet. -->
  <xsl:decimal-format name="f" decimal-separator="*">text</xsl:decimal-format>
  <xsl:template match="/">
    <out><xsl:value-of select="doc/@n"/></out>
  </xsl:template>
</xsl:stylesheet>