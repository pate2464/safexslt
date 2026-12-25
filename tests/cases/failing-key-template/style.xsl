<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:key name="k" match="div" use="nope()"/>

  <xsl:template match="key('k','lookup')">KEYMATCH</xsl:template>

  <xsl:template match="/">
    <r><xsl:apply-templates select="doc/div"/></r>
  </xsl:template>

</xsl:stylesheet>