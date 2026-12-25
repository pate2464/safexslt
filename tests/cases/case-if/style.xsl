<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out><xsl:if test="doc/yes"><y>Y</y></xsl:if><xsl:if test="doc/no">N</xsl:if><xsl:if test="0">Z</xsl:if><xsl:if test="doc/empty">E</xsl:if></out>
  </xsl:template>
</xsl:stylesheet>