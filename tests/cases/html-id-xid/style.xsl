<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<xsl:for-each select="descendant-or-self::*">E[<xsl:value-of select="name()"/>]<xsl:for-each select="@*"> <xsl:value-of select="name()"/>=<xsl:value-of select="."/>|</xsl:for-each>
</xsl:for-each>
foo=<xsl:value-of select="count(id('foo'))"/>:<xsl:for-each select="id('foo')"><xsl:value-of select="name()"/></xsl:for-each>;
one=<xsl:value-of select="count(id('1abc'))"/>:<xsl:for-each select="id('1abc')"><xsl:value-of select="name()"/></xsl:for-each>;
colon=<xsl:value-of select="count(id('a:b'))"/>:<xsl:for-each select="id('a:b')"><xsl:value-of select="name()"/></xsl:for-each>;
upper=<xsl:value-of select="count(id('d'))"/>:<xsl:for-each select="id('d')"><xsl:value-of select="name()"/></xsl:for-each>;
twotokens=<xsl:value-of select="count(id('foo bar'))"/>:<xsl:for-each select="id('foo bar')"><xsl:value-of select="name()"/></xsl:for-each>;
</xsl:template>
</xsl:stylesheet>