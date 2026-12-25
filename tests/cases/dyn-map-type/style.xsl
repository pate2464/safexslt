<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
xmlns:d="http://exslt.org/dynamic">
<xsl:template match="/"><out><xsl:value-of select="d:map(1,'x')"/></out></xsl:template>
</xsl:stylesheet>