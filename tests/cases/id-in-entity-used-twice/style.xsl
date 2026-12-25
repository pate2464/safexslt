<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output omit-xml-declaration="yes"/>
<xsl:template match="/">
<xsl:copy-of select="."/>
<xsl:for-each select="id('i j k')">
[<xsl:value-of select="concat(position(), ' ', name(), ' ', @xml:id, ' parent ', name(..), ' ', count(ancestor::*), ' ', count(ancestor-or-self::node()), ' ', count(following-sibling::node()), ' ', count(preceding-sibling::node()))"/>|<xsl:copy-of select="."/>]</xsl:for-each>
<xsl:apply-templates select="id('i')"/>
</xsl:template>
<xsl:template match="r//b">in the document</xsl:template>
<xsl:template match="b">outside</xsl:template>
</xsl:stylesheet>
