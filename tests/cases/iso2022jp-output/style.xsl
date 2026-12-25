<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- ISO-2022-JP output: a state-tracked escape-sequence writer. The X 0208
       characters ride ONE `ESC $ B` ... `ESC ( B` run per transition; the yen
       sign and overline ride `ESC ( J`; X 0212, halfwidth katakana, the C1
       controls and 漢 (not in the judge's grid) become decimal char-refs.
       ONE platform split (probed on both judges): after a Roman-set character
       the Windows oracle switches for ANY following byte, the Linux judge lets
       0x21..=0x7E ride bare — the yen before the space and the TRAILING yen
       (before `</out>`) pin it. -->
  <xsl:output method="xml" encoding="ISO-2022-JP" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>