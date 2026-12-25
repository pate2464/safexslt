<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
xmlns:ex="http://exslt.org/common">
<xsl:template match="/"><out><xsl:value-of select="ex:node-set(1,2)"/></out></xsl:template>
</xsl:stylesheet>