<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- No strip-space/preserve-space: style->stripSpaces is NULL, the walk is
     skipped (xsltNeedElemSpaceHandling), and all whitespace is preserved. -->
<xsl:template match="/">
  <xsl:apply-templates/>
</xsl:template>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>