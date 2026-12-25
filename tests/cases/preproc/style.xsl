<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- Preprocessing removes comments/PIs/blank text from the stylesheet
       (xslt.c:3487); none of it may reach the output. -->
  <!-- top comment -->
  <?pi data?>
  <xsl:output version="1.1"/>
  <xsl:template match="@*|node()">
    <!-- body comment -->
    <xsl:copy>
      <xsl:apply-templates select="@*|node()"/>
    </xsl:copy>
  </xsl:template>
</xsl:stylesheet>