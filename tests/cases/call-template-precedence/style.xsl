<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <!-- The same named template in the principal AND the import: xsltFindTemplate
       walks the chain from the principal (imports.c:415-421), so the
       PRINCIPAL's declaration wins. Pins the engine-start comp->templ cache
       (transform.c:4744-4747) keeping that precedence. -->
  <xsl:import href="imp.xsl"/>

  <xsl:template match="/">
    <out><xsl:call-template name="t"/></out>
  </xsl:template>

  <xsl:template name="t">FROM-PRINCIPAL</xsl:template>

</xsl:stylesheet>