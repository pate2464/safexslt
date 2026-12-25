<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="page"><r><xsl:value-of select="string(document('data.xml'))"/></r></xsl:template>
</xsl:stylesheet>
