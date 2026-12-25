<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- a comment before the html root does NOT break the walk (only elements and non-blank text do,
     transform.c:6106-6109) — the comment is copied into the result and the html detection still fires. Probe
     G11. -->
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>