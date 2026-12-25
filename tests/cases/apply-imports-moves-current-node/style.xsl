<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:al="urn:al">
  <!-- The built-in rules behind xsl:apply-imports leave the last child as the current node. -->
  <xsl:output method="xml" indent="yes"/>
  <xsl:template match="r|a|b">
    <xsl:element name="in-{name()}">
      <xsl:apply-imports/>
      <xsl:value-of select="concat(name(), '/', name(current()))"/>
      <avt t="{name()}"/>
      <xsl:element name="e"><xsl:value-of select="name()"/></xsl:element>
      <xsl:copy><xsl:value-of select="name()"/></xsl:copy>
      <xsl:variable name="v" select="name()"/>
      <xsl:variable name="w"><xsl:value-of select="name()"/></xsl:variable>
      <xsl:value-of select="concat($v, '/', $w)"/>
      <xsl:if test="self::r"><still-r/></xsl:if>
      <xsl:for-each select="*"><xsl:sort select="current()/@k"/><xsl:value-of select="@k"/></xsl:for-each>
      <l><xsl:apply-imports/></l>
      <avt t="{name()}"/>
    </xsl:element>
  </xsl:template>
</xsl:stylesheet>
