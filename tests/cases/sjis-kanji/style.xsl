<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- JIS X 0208 / X 0213 kanji (leads 0x88..0x9F and 0xE0..0xF9) in a SHIFT_JIS result, element text and an
       attribute value. -->
  <xsl:output method="xml" encoding="SHIFT_JIS" omit-xml-declaration="yes" indent="no"/>

  <xsl:template match="/">
    <out><xsl:apply-templates select="node()|@*"/></out>
  </xsl:template>

  <xsl:template match="node()|@*">
    <xsl:copy>
      <xsl:apply-templates select="node()|@*"/>
    </xsl:copy>
  </xsl:template>
</xsl:stylesheet>