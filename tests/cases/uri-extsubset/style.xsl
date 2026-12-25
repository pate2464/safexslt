<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/doc"><out><xsl:value-of select="concat('[', unparsed-entity-uri('ext'), ']')"/></out></xsl:template>
</xsl:stylesheet>