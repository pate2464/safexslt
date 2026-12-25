<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="zz:v" select="1"/>
<xsl:template match="/">
  <out><xsl:value-of select="$zz:v"/></out>
</xsl:template>
</xsl:stylesheet>