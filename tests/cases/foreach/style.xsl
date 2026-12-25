<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text" omit-xml-declaration="yes"/>
<xsl:variable name="d" select="document('res.xml')"/>
<xsl:template match="/"><out>FOREACH=[<xsl:for-each select="$d//res"><xsl:value-of select="unparsed-entity-uri('img')"/></xsl:for-each>]</out></xsl:template>
</xsl:stylesheet>