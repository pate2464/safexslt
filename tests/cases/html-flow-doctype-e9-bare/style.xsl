<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">E<xsl:for-each select="descendant-or-self::*">[<xsl:value-of select="name()"/>]<xsl:for-each select="@*"> <xsl:value-of select="name()"/>=<xsl:value-of select="."/>|</xsl:for-each></xsl:for-each>T[<xsl:for-each select="//text()"><xsl:value-of select="."/></xsl:for-each>]
</xsl:template>
</xsl:stylesheet>
