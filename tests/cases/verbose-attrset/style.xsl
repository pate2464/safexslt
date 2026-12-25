<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:attribute-set name="s"><xsl:attribute name="k">v</xsl:attribute></xsl:attribute-set>
<xsl:template match="/"><xsl:element name="out" use-attribute-sets="s"><xsl:value-of select="count(//a)"/></xsl:element></xsl:template>
</xsl:stylesheet>