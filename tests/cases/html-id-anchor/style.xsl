<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<xsl:for-each select="descendant-or-self::*">E[<xsl:value-of select="name()"/>]<xsl:for-each select="@*"> <xsl:value-of select="name()"/>=<xsl:value-of select="."/>|</xsl:for-each>
</xsl:for-each>
bar=<xsl:value-of select="count(id('bar'))"/>:<xsl:for-each select="id('bar')"><xsl:value-of select="name()"/></xsl:for-each>;
q=<xsl:value-of select="count(id('q'))"/>:<xsl:for-each select="id('q')"><xsl:value-of select="name()"/></xsl:for-each>;
BAR=<xsl:value-of select="count(id('BAR'))"/>:<xsl:for-each select="id('BAR')"><xsl:value-of select="name()"/></xsl:for-each>;
empty=<xsl:value-of select="count(id(''))"/>;
</xsl:template>
</xsl:stylesheet>