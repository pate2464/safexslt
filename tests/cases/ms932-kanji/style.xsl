<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- ms932 output transcoding: the Windows oracle has no iconv module, so
       the bytes stay UTF-8 there; the Linux judge transcodes through a
       CP932-family charmap that agrees with the Shift_JIS table on exactly
       these characters (hiragana, kanji, and one char-ref), so one case pins
       the whole road on both platforms. -->
  <xsl:output method="xml" encoding="ms932"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>