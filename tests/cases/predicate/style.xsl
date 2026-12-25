<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="d" select="document('res.xml')"/>
<xsl:template match="/"><out>R=[<xsl:for-each select="$d//res[unparsed-entity-uri('img')]">Y</xsl:for-each>]I=[<xsl:for-each select="$d//res[unparsed-entity-uri('only')]">Y</xsl:for-each>]</out></xsl:template>
</xsl:stylesheet>