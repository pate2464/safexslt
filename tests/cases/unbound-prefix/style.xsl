<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- xslt.c:1440-1444: xsltGetQNameURI nulls the name for an unresolvable
       prefix -> warning + RETURN (probe E3), the text child is not checked.
       general/bug-203 is the same shape. -->
  <xsl:decimal-format name="p:f" decimal-separator="*">text</xsl:decimal-format>
  <xsl:template match="/">
    <out><xsl:value-of select="doc/@n"/></out>
  </xsl:template>
</xsl:stylesheet>