<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><v><xsl:number value="unparsed-entity-uri()"/></v><w><xsl:number value="substring('ab')"/></w><u><xsl:number value="concat()"/></u></xsl:template>
</xsl:stylesheet>