<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out><a><xsl:value-of select="nosuchfn(last(1,2))"/></a></out>
</xsl:template>
</xsl:stylesheet>