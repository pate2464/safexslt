<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- cp932 output: the uppercase ROMAN NUMERALS are the extension band where
       the two platforms' charmaps disagree on the BYTES — Windows puts them in
       the fa40..fa49 band, Linux in 8754..875D. Both map them, so one case pins
       the split: it can only pass on both platforms if each platform's bytes are
       the ones its charmap uses. -->
  <xsl:output method="xml" encoding="cp932" omit-xml-declaration="yes" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>