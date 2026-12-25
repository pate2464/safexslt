<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the implicit path's not-found version writes NO doctype — the ids stay NULL and xmlCreateIntSubset is
     never called (transform.c:6124-6131), unlike the explicit method="html" path's default. Probe D2. -->
<xsl:output version="bogus"/>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>