<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- An element with an id inside an entity belongs to the document. -->
<xsl:output method="text" encoding="UTF-8"/>
<xsl:template match="/">
<xsl:value-of select="name(id('x')/..)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="count(id('x')/following::*)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="count(id('x')/preceding::*)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="name(id('y')/..)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="id('n')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="count(id('x y n o'))"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
