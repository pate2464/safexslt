<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:param name="a"/>
  <xsl:param name="b"/>
  <xsl:template match="/"><out><a><xsl:value-of select="$a"/></a><b><xsl:value-of select="$b"/></b></out></xsl:template>
</xsl:stylesheet>