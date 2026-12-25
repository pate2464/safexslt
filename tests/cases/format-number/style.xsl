<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:decimal-format name="czf" decimal-separator="," grouping-separator=" "/>
  <xsl:decimal-format xmlns:n="urn:m213c" name="n:fmt" decimal-separator="." grouping-separator="!"/>
  <xsl:template match="/">
    <out><a><xsl:value-of select="format-number(1000000,'#,##0')"/></a>
    <b><xsl:value-of select="format-number(1000000,'#,##0','czf')"/></b>
    <c xmlns:n="urn:m213c"><xsl:value-of select="format-number(1234567.891,'#,##0.00','n:fmt')"/></c>
    <d><xsl:value-of select="format-number('x','0')"/></d>
    <e><xsl:value-of select="format-number(1 div 0,'0')"/></e>
    <f><xsl:value-of select="format-number(-0.5,'#')"/></f>
    <g><xsl:value-of select="format-number(0.5,'0.0%')"/></g>
    </out>
  </xsl:template>
</xsl:stylesheet>