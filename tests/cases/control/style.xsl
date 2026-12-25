<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="d" select="document('res.xml')"/>
<xsl:template match="/"><out>A=[<xsl:value-of select="unparsed-entity-uri('img')"/>]B=[<xsl:value-of select="count($d//res)"/>]</out></xsl:template>
</xsl:stylesheet>