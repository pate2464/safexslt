<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- cp932 output: the CP932 charmap maps the extension characters ① ② ～
       (8740/8741/8160) on BOTH platforms, but U+2014 is platform-split —
       Windows char-refs it (&#8212;), the Linux judge maps 815C. One case pins
       the shared extensions and the split together. -->
  <xsl:output method="xml" encoding="cp932" omit-xml-declaration="yes" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>