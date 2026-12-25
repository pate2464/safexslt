<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- implicit output-method detection (transform.c:6096-6134). With NO xsl:output/@method, a no-namespace
     <html> root that is the first significant child of the result makes the save path run the HTML serializer
     (xsltutils.c:1592-1593) — no declaration, meta charset, indent by default. Probe G1. -->
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>