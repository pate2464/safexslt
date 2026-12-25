<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- the import @href resolves against the import element's OWN xml:base chain (imports.c:135
       xmlNodeGetBase). A xml:base carrying %5F ('_') must be unescaped inside xmlBuildURI, so the href loads
       sub_/inc.xsl, not sub%5F/inc.xsl. -->
  <xsl:import xml:base="sub%5F/" href="inc.xsl"/>
  <xsl:template match="/"><xsl:apply-templates/></xsl:template>
</xsl:stylesheet>