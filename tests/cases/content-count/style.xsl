<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="r">cnt=<xsl:value-of select="count(node())"/>val=[<xsl:value-of select="."/>]<xsl:for-each select="node()"><xsl:value-of select="name()"/></xsl:for-each>
</xsl:template>
</xsl:stylesheet>