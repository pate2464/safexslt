<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o><xsl:for-each select="//item">
  <x id="{@id}">
    <a><xsl:value-of select="count(//item[@cat=current()/@cat])"/></a>
    <b><xsl:value-of select="//item[.=current()]/@id"/></b>
    <c><xsl:copy-of select="//item[@cat=current()/@cat]/price"/></c>
    <d><xsl:if test="//item[@id=current()/@id][@cat='toy']">toy</xsl:if></d>
    <e><xsl:apply-templates select="//item[@cat=current()/@cat]/name"/></e>
  </x>
</xsl:for-each></o></xsl:template>
</xsl:stylesheet>
