<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:template match="/">
    <out><xsl:apply-templates/></out>
  </xsl:template>

  <xsl:template match="b[my:c]" xmlns:my="http://my/namespace">
    <hit/>
  </xsl:template>

</xsl:stylesheet>