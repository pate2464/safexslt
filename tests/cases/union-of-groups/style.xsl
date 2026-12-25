<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:exsl="http://exslt.org/common" xmlns:str="http://exslt.org/strings" xmlns:dyn="http://exslt.org/dynamic" extension-element-prefixes="exsl str dyn"><!-- Nodes of several documents: a group sorts them, generate-id() compares them. -->
<xsl:output indent="yes"/>
<xsl:variable name="g0" select="/r/i[position() > 1]"/><xsl:variable name="g1" select="/r/i"/>
<xsl:template match="/"><o>
<a><xsl:value-of select="str:tokenize(1) | $g1"/></a><a><xsl:value-of select="$g1 | str:tokenize(1)"/></a>
<a><xsl:value-of select="str:tokenize(1) | ($g0|$g1)"/></a><a><xsl:value-of select="dyn:evaluate('str:tokenize(1)') | ($g0|$g1)"/></a>
<b><xsl:for-each select="str:tokenize(1) | ($g0|$g1)"><xsl:value-of select="concat('[',.,']')"/></xsl:for-each></b>
<b><xsl:for-each select="$g0|$g1"><xsl:value-of select="concat('[',.,']')"/></xsl:for-each></b>
<b><xsl:for-each select="str:tokenize('1 2') | $g0|$g1"><xsl:value-of select="concat('[',.,']')"/></xsl:for-each></b>
<b><xsl:for-each select="$g0|$g1|str:tokenize('1 2') "><xsl:value-of select="concat('[',.,']')"/></xsl:for-each></b>
<id><xsl:value-of select="generate-id(str:tokenize(1) | ($g0|$g1))"/> <xsl:value-of select="generate-id($g0|$g1)"/></id>
<id><xsl:value-of select="generate-id(dyn:map(($g0 | $g1), '.'))"/> <xsl:value-of select="generate-id(/r/i[1])"/><xsl:value-of select="generate-id(/r/i[2])"/></id>
<id><xsl:value-of select="generate-id(/r/i[3] | str:tokenize('1') | /r/i[1])"/> <xsl:value-of select="generate-id(/r/i[1])"/></id>
</o></xsl:template></xsl:stylesheet>
