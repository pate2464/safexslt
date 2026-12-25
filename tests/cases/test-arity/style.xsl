<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:t="http://xmlsoft.org/XSLT/">
<xsl:template match="/"><out><xsl:value-of select="t:test()"/></out></xsl:template>
</xsl:stylesheet>