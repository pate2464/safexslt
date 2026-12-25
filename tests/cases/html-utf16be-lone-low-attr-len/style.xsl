<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">L[<xsl:value-of select="string-length(//@a)"/>]|V[<xsl:value-of select="//@a"/>]|C[<xsl:value-of select="contains(//@a,'x')"/>]|EQ3[<xsl:value-of select="string-length(//@a) = 3"/>]|EQ8[<xsl:value-of select="string-length(//@a) = 8"/>]|N[<xsl:value-of select="concat(string-length(//@a), 'z')"/>]</xsl:template>
</xsl:stylesheet>