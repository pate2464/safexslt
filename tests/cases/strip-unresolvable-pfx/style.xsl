<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- Prefix "p" is undeclared: xsltGetQNameURI sets the URI pointer to NULL, so
     no (name, URI) entry is added (probe F). The gate still opens, but no element
     matches, so nothing is stripped. -->
<xsl:strip-space elements="p:a"/>
<xsl:template match="/">
  <xsl:apply-templates/>
</xsl:template>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>