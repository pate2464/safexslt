<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- libxslt unescapes the import @href inside xmlBuildURI (imports.c:136), so a href carrying %2E ('.')
       must load inc.xsl. -->
  <xsl:import href="inc%2Exsl"/>
  <xsl:template match="/"><xsl:apply-templates/></xsl:template>
</xsl:stylesheet>