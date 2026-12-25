<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the implicit path's DOCTYPE (transform.c:6119-6133) — version "4.01" (no method) resolves through
     xsltGetHTMLIDs to the 4.01 Transitional ids. Probe D1. -->
<xsl:output version="4.01"/>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>