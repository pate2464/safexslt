<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/doc"><out><xsl:value-of select="unparsed-entity-uri('test')"/><xsl:text>|</xsl:text><xsl:value-of select="unparsed-entity-uri('int')"/><xsl:text>|</xsl:text><xsl:value-of select="unparsed-entity-uri('nope')"/></out></xsl:template>
</xsl:stylesheet>