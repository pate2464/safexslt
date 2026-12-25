<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<xsl:for-each select="descendant-or-self::*">E[<xsl:value-of select="name()"/>]<xsl:for-each select="@*"> <xsl:value-of select="name()"/>=<xsl:value-of select="."/>|</xsl:for-each>
</xsl:for-each>
foo=<xsl:value-of select="count(id('foo'))"/>:<xsl:for-each select="id('foo')"><xsl:value-of select="name()"/></xsl:for-each>;
bar=<xsl:value-of select="count(id('bar'))"/>:<xsl:for-each select="id('bar')"><xsl:value-of select="name()"/></xsl:for-each>;
FOO=<xsl:value-of select="count(id('FOO'))"/>:<xsl:for-each select="id('FOO')"><xsl:value-of select="name()"/></xsl:for-each>;
none=<xsl:value-of select="count(id('nope'))"/>;
</xsl:template>
</xsl:stylesheet>