<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:set="http://exslt.org/sets" exclude-result-prefixes="set">
  <xsl:output indent="yes"/>
  <xsl:key name="k" match="*" use="@z"/>
  <xsl:template match="/"><o><xsl:apply-templates select="//@*"/></o></xsl:template>
  <xsl:template match="@*"><a n="{name()}"><xsl:apply-templates/></a></xsl:template>
  <xsl:template match="text()">
    <t up="{name(..)}" up2="{name(../..)}" all="{count(ancestor::node())}" same="{generate-id(..) = generate-id(../../@*[. = current()])}" root="{name(/*)}" after="{count(following::node())}" key="{name(key('k', '5'))}" sorted="{count(../..|..|.)}"/>
    <n><xsl:number level="any" count="@*|*|text()"/>|<xsl:number level="multiple" count="*|@*|text()"/>|<xsl:number level="any"/></n>
    <xsl:for-each select="..|../..|."><u n="{name()}"/></xsl:for-each>
  </xsl:template>
  <xsl:template match="b/@z/text()">in b</xsl:template>
  <xsl:template match="@x/text()"><xsl:for-each select=".."><xsl:value-of select="name()"/></xsl:for-each></xsl:template>
</xsl:stylesheet>
