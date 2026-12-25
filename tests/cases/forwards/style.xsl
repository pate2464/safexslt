<?xml version="1.0"?>
<xsl:stylesheet version="2.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- forwards_compatible: version "2.0" makes libxslt ignore unknown
       top-level xsl elements (xslt.c:6246) with a warning instead of
       rejecting them. -->
  <xsl:nonsense/>
  <xsl:template match="@*|node()">
    <xsl:copy>
      <xsl:apply-templates select="@*|node()"/>
    </xsl:copy>
  </xsl:template>
</xsl:stylesheet>