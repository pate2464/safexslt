<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:decimal-format name="f" decimal-separator="*" grouping-separator="!"/>
  <xsl:template match="/">
    <out><xsl:value-of select="doc/@n"/></out>
  </xsl:template>
</xsl:stylesheet>