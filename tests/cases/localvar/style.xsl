<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="d" select="document('res.xml')"/>
<xsl:template match="/"><out><xsl:apply-templates select="$d//res"/></out></xsl:template>
<xsl:template match="res"><v><xsl:variable name="u" select="unparsed-entity-uri('img')"/><xsl:value-of select="$u"/></v></xsl:template>
</xsl:stylesheet>