<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- the `sjis` alias on the text method, kanji + hiragana + halfwidth katakana + ASCII in one run, and one
       code point the table does not cover (U+4E02), which stays a decimal character reference. -->
  <xsl:output method="text" encoding="sjis"/>

  <xsl:template match="/">
    <xsl:value-of select="//doc"/>
  </xsl:template>
</xsl:stylesheet>