<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="d" select="document('res.xml')"/>
<xsl:variable name="root" select="/"/>
<xsl:template match="/"><out>NEST=[<xsl:for-each select="$d//res"><xsl:for-each select="$root//in/namespace::*"><xsl:value-of select="name()"/><xsl:text>=</xsl:text><xsl:value-of select="unparsed-entity-uri('img')"/><xsl:text>;</xsl:text></xsl:for-each>]</xsl:for-each>]</out></xsl:template>
</xsl:stylesheet>