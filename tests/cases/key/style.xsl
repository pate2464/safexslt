<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="d" select="document('res.xml')"/>
<xsl:key name="k" match="res" use="unparsed-entity-uri('img')"/>
<xsl:template match="/"><out><xsl:apply-templates select="$d//res"/></out></xsl:template>
<xsl:template match="res"><v><xsl:value-of select="count(key('k',unparsed-entity-uri('img')))"/><xsl:text>|</xsl:text><xsl:value-of select="count(key('k','nope'))"/></v></xsl:template>
</xsl:stylesheet>