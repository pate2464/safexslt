<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><out>ok</out></xsl:template>
  <xsl:decimal-format name="f" decimal-separator="-"/>
  <xsl:include href="mid.xsl"/>
  <xsl:attribute-set/>
</xsl:stylesheet>