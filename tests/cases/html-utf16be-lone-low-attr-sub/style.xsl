<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">L[<xsl:value-of select="string-length(//@a)"/>]|S1[<xsl:value-of select="substring(//@a,1,2)"/>]|S2[<xsl:value-of select="substring(//@a,2,2)"/>]|T1[<xsl:value-of select="translate(//@a,'x','y')"/>]|T2[<xsl:value-of select="translate(//@a,'y','x')"/>]|C[<xsl:value-of select="contains(//@a,'x')"/>]</xsl:template>
</xsl:stylesheet>