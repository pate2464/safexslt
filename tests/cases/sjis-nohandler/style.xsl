<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- ms932: the Windows oracle carries no iconv module, so the bytes stay
       UTF-8 there and the declaration still names it; the Linux judge
       transcodes through a CP932-family charmap that agrees with the
       Shift_JIS table on these two hiragana (829F 82EF). -->
  <xsl:output method="xml" encoding="ms932"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>