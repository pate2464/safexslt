<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
  <out><xsl:number format="{1+}"/><xsl:call-template name="t"/></out>
</xsl:template>
<xsl:template name="t">
  <xsl:param name="p" select="document('missing-file.xml')"/>
  <r/>
</xsl:template>
</xsl:stylesheet>