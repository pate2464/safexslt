<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- A small manual: numbered headings, a table of contents, notes and cross references. -->
<xsl:import href="base.xsl"/>
<xsl:output method="xml" indent="yes" doctype-public="-//W3C//DTD XHTML 1.0 Strict//EN"
  doctype-system="http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd"/>
<xsl:strip-space elements="manual section"/>
<xsl:key name="id" match="section" use="@id"/>
<xsl:template match="/manual">
  <html><body><ol class="toc"><xsl:apply-templates select="section" mode="toc"/></ol>
    <xsl:apply-templates select="section"/>
    <xsl:if test="//note"><hr/><xsl:apply-templates select="//note" mode="end"/></xsl:if>
  </body></html>
</xsl:template>
<xsl:template match="section" mode="toc">
  <li><a href="#{@id}"><xsl:value-of select="title"/></a>
    <xsl:if test="section"><ol><xsl:apply-templates select="section" mode="toc"/></ol></xsl:if></li>
</xsl:template>
<xsl:template match="ref">
  <xsl:for-each select="key('id', @to)">
    <xsl:text>section </xsl:text><xsl:number level="multiple" format="1.a"/>
  </xsl:for-each>
</xsl:template>
<xsl:template match="para"><xsl:apply-imports/></xsl:template>
<xsl:template match="para[@kind = 'warning']"><div class="warning"><xsl:apply-imports/></div></xsl:template>
<xsl:template match="note"><sup><xsl:number level="any" count="note" format="i"/></sup></xsl:template>
<xsl:template match="note" mode="end"><p><xsl:number level="any" count="note" format="i. "/><xsl:apply-templates/></p></xsl:template>
</xsl:stylesheet>
