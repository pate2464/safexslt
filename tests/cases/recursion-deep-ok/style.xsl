<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- the depth guard must not fire on a LEGAL deep chain. 60 nested elements is far below xsltMaxDepth =
       3000, so both sides must succeed and agree byte for byte. -->
  <xsl:template match="n">
    <xsl:apply-templates/>
  </xsl:template>
</xsl:stylesheet>