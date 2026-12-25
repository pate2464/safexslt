<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><result><xsl:value-of select="generate-id(/)"/><xsl:text>|</xsl:text><xsl:value-of select="generate-id(root/a)"/><xsl:text>|</xsl:text><xsl:value-of select="generate-id(root/a)"/><xsl:text>|</xsl:text><xsl:value-of select="generate-id(root/a[2])"/></result></xsl:template>
</xsl:stylesheet>