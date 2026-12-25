<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:exsl="http://exslt.org/common"
  xmlns:set="http://exslt.org/sets" xmlns:math="http://exslt.org/math" exclude-result-prefixes="exsl set math">
<!-- Settings with defaults and overrides, copied and checked: node sets, copies, comments, CDATA. -->
<xsl:output method="xml" indent="yes" cdata-section-elements="script"/>
<xsl:variable name="defaults">
  <set name="port" value="80"/><set name="host" value="localhost"/><set name="limit" value="10"/>
</xsl:variable>
<xsl:template match="@*|node()"><xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy></xsl:template>
<xsl:template match="server">
  <xsl:variable name="own" select="set/@name"/>
  <xsl:copy>
    <xsl:apply-templates select="@*"/>
    <xsl:apply-templates select="node()"/>
    <xsl:comment> defaults </xsl:comment>
    <xsl:for-each select="exsl:node-set($defaults)/set[not(@name = $own)]">
      <set><xsl:copy-of select="@*"/><xsl:attribute name="default">yes</xsl:attribute></set>
    </xsl:for-each>
  </xsl:copy>
</xsl:template>
<xsl:template match="set/@value[. = '']"><xsl:attribute name="value">none</xsl:attribute></xsl:template>
<xsl:template match="servers">
  <xsl:copy>
    <xsl:apply-templates/>
    <names><xsl:for-each select="set:distinct(server/set/@name)"><xsl:sort/><xsl:value-of select="."/>;</xsl:for-each></names>
    <highest><xsl:value-of select="math:max(server/set[@name = 'limit']/@value)"/></highest>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>
