<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:template match="*" xmlns:my="http://my/namespace">
    <xsl:variable name="v" select="my:item"/>
    <v><xsl:value-of select="$v"/></v>
  </xsl:template>

</xsl:stylesheet>