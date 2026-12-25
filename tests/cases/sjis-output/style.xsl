<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- s1: xalan/output/output73's shape — HTML method + SHIFT_JIS. -->
  <xsl:output method="html" encoding="SHIFT_JIS"/>

  <xsl:template match="/">
    <HTML>
      <HEAD/>
      <body>
        <xsl:apply-templates select="node()"/>
      </body>
    </HTML>
  </xsl:template>

  <xsl:template match="node()|@*">
    <xsl:copy>
      <xsl:apply-templates select="node()|@*"/>
    </xsl:copy>
  </xsl:template>
</xsl:stylesheet>