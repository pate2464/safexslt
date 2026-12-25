<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- id() takes a list, with blanks anywhere; so does a pattern. -->
<xsl:output method="text" encoding="UTF-8"/>
<xsl:template match="/"><xsl:value-of select="concat(count(id('  a')), count(id(' a  b ')), count(id('a b')), count(id('  ')))"/><xsl:apply-templates select="//w"/></xsl:template>
<xsl:template match="w">-</xsl:template><xsl:template match="id(' a b')">+</xsl:template>
</xsl:stylesheet>
