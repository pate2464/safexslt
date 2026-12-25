<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- xsl:strip-space on element "a": the blank text children of every <a> are
     removed at transform start (xsltApplyStripSpaces, transform.c:6012), BEFORE
     any template runs. The identity copy then reflects the stripped tree. -->
<xsl:strip-space elements="a"/>
<xsl:template match="/">
  <xsl:apply-templates/>
</xsl:template>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>