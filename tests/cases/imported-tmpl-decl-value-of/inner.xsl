<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:template match="*" xmlns:my="http://my/namespace">
    <xsl:value-of select="my:item"/>
  </xsl:template>

</xsl:stylesheet>