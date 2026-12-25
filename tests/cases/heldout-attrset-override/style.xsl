<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:attribute-set name="a"><xsl:attribute name="w">1</xsl:attribute><xsl:attribute name="c">red</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="b" use-attribute-sets="a"><xsl:attribute name="w">2</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><o><t xsl:use-attribute-sets="a" w="9"/><t w="9" xsl:use-attribute-sets="a"/><t xsl:use-attribute-sets="b" w="{1+6}"/></o></xsl:template>
</xsl:stylesheet>
