<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- cp932 output: YEN SIGN and OVERLINE are the two JIS X 0201 symbols whose
       single bytes (0x5C, 0x7E) the CP932 charmap gives to the ASCII backslash
       and tilde instead, so Windows's charmap has NO entry and both come back as
       decimal character references; Linux's charmap keeps them and writes the
       single bytes. One case pins the difference: it passes on both platforms
       only if each emits its own shape. -->
  <xsl:output method="xml" encoding="cp932" omit-xml-declaration="yes" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>