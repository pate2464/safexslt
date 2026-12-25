<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:my="my://own.uri">

  <!-- No extension-element-prefixes here on purpose: the token is the import's. -->
  <xsl:import href="imp.xsl"/>

  <xsl:template match="/">
    <out><xsl:value-of select="my:imported()"/></out>
  </xsl:template>

</xsl:stylesheet>