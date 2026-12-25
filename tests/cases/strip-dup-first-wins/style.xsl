<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- Two declarations for the same element: xmlHashAddEntry2 does NOT overwrite,
     so the FIRST declaration wins (hash.c, probes A/B). strip-space comes first,
     so <a> is stripped despite the later preserve-space. -->
<xsl:strip-space elements="a"/>
<xsl:preserve-space elements="a"/>
<xsl:template match="/">
  <xsl:apply-templates/>
</xsl:template>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>