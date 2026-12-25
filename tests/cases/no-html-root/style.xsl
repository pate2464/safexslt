<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- The doctype is computed at transform time regardless of the result's root
     (probe A13): version="5" still writes <!DOCTYPE html> before a non-html
     root, and htmlSetMetaEncoding finds nothing to land on (no html/head/meta
     at top level) → no meta. -->
<xsl:output method="html" version="5"/>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>