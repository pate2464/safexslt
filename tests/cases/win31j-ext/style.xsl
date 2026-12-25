<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- windows-31j output: joins the ms932 arm on Linux (the CP932-family
       charmap, ①→8740); the Windows oracle has no iconv module and answers
       plain text, so the bytes stay UTF-8 there. -->
  <xsl:output method="xml" encoding="windows-31j" omit-xml-declaration="yes" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>