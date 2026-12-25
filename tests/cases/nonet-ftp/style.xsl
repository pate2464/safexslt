<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- nonet ftp -->
  <xsl:template match="/">
    <out foo="{document('ftp://example.invalid/m215b3b.xml')}"/>
  </xsl:template>
</xsl:stylesheet>