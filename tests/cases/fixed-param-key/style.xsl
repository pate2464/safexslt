<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- An expression on the command line can use the keys of the stylesheet. -->
<xsl:output method="text" encoding="UTF-8"/>
<xsl:key name="k" match="i" use="@n"/>
<xsl:param name="a"/>
<xsl:template match="/">
<xsl:value-of select="$a"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="count($a)"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
