<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the recovery shape with a directory component. options.json runs `-o "nodir%2Fx%3Cy.xml"`: the mkdir walk
     sees the UNESCAPED path "nodir/x&lt;y.xml" and creates nodir (security.c:322-330), the unescaped attempt
     still cannot open (the character cannot exist on Windows, EINVAL), and the raw name recovers. Both sides
     SUCCEED, so the regular difftest compares the file; the failed attempt's line is stderr-only here. -->
  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
</xsl:stylesheet>