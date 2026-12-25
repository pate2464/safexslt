<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="d" select="document('res.xml')"/>
<xsl:template match="/"><out>F=[<xsl:for-each select="$d//res"><xsl:value-of select="unparsed-entity-uri('img')"/></xsl:for-each>]A=[<xsl:value-of select="unparsed-entity-uri('img')"/>]</out></xsl:template>
</xsl:stylesheet>