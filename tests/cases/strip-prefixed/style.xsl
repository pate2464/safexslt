<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                  xmlns:p="urn:p">
<!-- Namespace-aware: "p:a" resolves to (local "a", URI "urn:p"). Only an element
     in that namespace matches; a same-named element in another namespace does
     not (imports.c:349 xsltFindElemSpaceHandling). -->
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