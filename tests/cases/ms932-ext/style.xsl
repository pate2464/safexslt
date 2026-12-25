<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- ms932 output: the Windows oracle has no iconv module, so the bytes stay
       UTF-8 there; the Linux judge transcodes through the CP932-family charmap
       (①→8740, U+2014→815C). One case pins the whole road on both platforms. -->
  <xsl:output method="xml" encoding="ms932" omit-xml-declaration="yes" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>