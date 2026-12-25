<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<xsl:template match="/">
  <out><xsl:apply-templates select="chapter"/></out>
</xsl:template>

<xsl:template match="chapter">
  <p><xsl:number level="multiple" count="chapter|section" format="1.2.3"/><xsl:value-of select="@name"/></p>
  <xsl:apply-templates select="section"/>
</xsl:template>

<xsl:template match="section">
  <p><xsl:number level="multiple" count="chapter|section" format="1.2.3"/><xsl:value-of select="@name"/></p>
</xsl:template>

</xsl:stylesheet>