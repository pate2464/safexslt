<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><v><xsl:number value="element-available()"/><w><xsl:number value="function-available()"/></w></v></xsl:template>
</xsl:stylesheet>