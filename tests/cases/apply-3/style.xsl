<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
  <out><xsl:apply-templates select="a" mode="zz:m"/></out>
</xsl:template>
<xsl:template match="a" mode="zz:m"><x/></xsl:template>
</xsl:stylesheet>