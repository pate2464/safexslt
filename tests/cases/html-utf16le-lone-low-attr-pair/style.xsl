<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">A[<xsl:value-of select="//@a"/>]T[<xsl:value-of select="//text()"/>]</xsl:template>
</xsl:stylesheet>
