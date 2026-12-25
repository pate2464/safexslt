<!-- The case-order attribute of xsl:sort, fixed, computed and with a language. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text" encoding="UTF-8"/>
<xsl:variable name="o" select="'upper'"/>
<xsl:template match="/">
<xsl:for-each select="l/i"><xsl:sort case-order="upper-first"/><xsl:value-of select="."/><xsl:text> </xsl:text></xsl:for-each><xsl:text>&#10;</xsl:text>
<xsl:for-each select="l/i"><xsl:sort case-order="lower-first"/><xsl:value-of select="."/><xsl:text> </xsl:text></xsl:for-each><xsl:text>&#10;</xsl:text>
<xsl:for-each select="l/i"><xsl:sort case-order="{$o}-first" lang="en"/><xsl:value-of select="."/><xsl:text> </xsl:text></xsl:for-each><xsl:text>&#10;</xsl:text>
<xsl:for-each select="l/i"><xsl:sort case-order="upper-first" order="descending"/><xsl:value-of select="."/><xsl:text> </xsl:text></xsl:for-each><xsl:text>&#10;</xsl:text>
<xsl:for-each select="l/i"><xsl:sort case-order="upper-first" data-type="number"/><xsl:value-of select="."/><xsl:text> </xsl:text></xsl:for-each><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
