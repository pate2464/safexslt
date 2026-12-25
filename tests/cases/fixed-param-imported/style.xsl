<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- A parameter can't set a variable, also not one of an imported stylesheet. -->
<xsl:import href="imported.xsl"/>
<xsl:output method="text" encoding="UTF-8"/>
<xsl:param name="b" select="'main'"/>
<xsl:template match="/">
<xsl:value-of select="$a"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="$b"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="$c"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
