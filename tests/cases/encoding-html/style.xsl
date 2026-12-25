<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- encoding="html" is libxml2's way to get entities, not a real encoding —
     htmlSetMetaEncoding refuses it (HTMLtree.c:172-174, returns -1) and the
     dump runs with NO meta touched (probe B7). -->
<xsl:output method="html" encoding="html"/>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>