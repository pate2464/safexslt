<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><result><xsl:value-of select="generate-id(root/namespace::d)"/><xsl:text>|</xsl:text><xsl:value-of select="generate-id(root)"/><xsl:text>|</xsl:text><xsl:value-of select="generate-id(/)"/></result></xsl:template>
</xsl:stylesheet>