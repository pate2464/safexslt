<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- The no-hyphen spelling `iso2022jp` resolves ONLY on Linux (the judge's
       iconv knows it); the difftest's Windows oracle passes it through as
       plain UTF-8 (probed). This case pins both halves: on Linux both sides
       transcode, on Windows both sides pass through. -->
  <xsl:output method="xml" encoding="iso2022jp" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>