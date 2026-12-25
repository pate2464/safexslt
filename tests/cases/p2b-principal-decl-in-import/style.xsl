<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:my="http://my/namespace">

  <xsl:import href="inner.xsl"/>

  <xsl:template match="/">
    <out><xsl:apply-templates/></out>
  </xsl:template>

</xsl:stylesheet>