<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:al="urn:al">
  <xsl:output method="text"/>
  <xsl:template match="r">
    <xsl:apply-templates select="@*"/>
    <xsl:for-each select="a/@*">|<xsl:apply-templates/><xsl:apply-templates mode="m"/></xsl:for-each>
  </xsl:template>
  <xsl:template match="@*">[<xsl:value-of select="name()"/>=<xsl:apply-templates/>]</xsl:template>
  <xsl:template match="text()" mode="m">(<xsl:value-of select="concat(., position(), last(), count(*))"/>)</xsl:template>
</xsl:stylesheet>
