<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- cp932 output: one character from each band of the extension set — the
       circled numbers, the squared CJK letters, the supplementary math
       operators, the halfwidth forms and a JIS X 0212 symbol — plus a code point
       no charmap carries, so the charref road stays pinned alongside them. -->
  <xsl:output method="xml" encoding="cp932" omit-xml-declaration="yes" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>