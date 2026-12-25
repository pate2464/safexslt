<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="d" select="document('res.xml')"/>
<xsl:template match="/"><out>NS=[<xsl:for-each select="$d//res/namespace::*"><xsl:value-of select="name()"/><xsl:text>=</xsl:text><xsl:value-of select="unparsed-entity-uri('img')"/><xsl:text>;</xsl:text></xsl:for-each>]ELEM=[<xsl:for-each select="$d//res"><xsl:value-of select="unparsed-entity-uri('img')"/><xsl:text>;</xsl:text></xsl:for-each>]</out></xsl:template>
</xsl:stylesheet>