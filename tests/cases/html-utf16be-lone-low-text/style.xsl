<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<xsl:for-each select="descendant-or-self::*|descendant-or-self::text()|descendant-or-self::comment()|descendant-or-self::processing-instruction()">
<xsl:choose>
<xsl:when test="self::text()">T[<xsl:value-of select="."/>]</xsl:when>
<xsl:when test="self::comment()">C[<xsl:value-of select="."/>]</xsl:when>
<xsl:when test="self::processing-instruction()">P[<xsl:value-of select="name()"/>=<xsl:value-of select="."/>]</xsl:when>
<xsl:otherwise>E[<xsl:value-of select="name()"/>]</xsl:otherwise>
</xsl:choose>|</xsl:for-each>
</xsl:template>
</xsl:stylesheet>
