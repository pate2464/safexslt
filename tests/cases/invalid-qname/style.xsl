<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- xslt.c:1430-1436: "0f" is not a valid QName -> warning + RETURN, which
       skips BOTH the attribute loop and the children check (probe E1), so the
       text child does NOT make the load fail. -->
  <xsl:decimal-format name="0f" decimal-separator="*">text</xsl:decimal-format>
  <xsl:template match="/">
    <out><xsl:value-of select="doc/@n"/></out>
  </xsl:template>
</xsl:stylesheet>