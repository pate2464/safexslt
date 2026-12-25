<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- ONE unescape, not two. options.json runs `-o "a%2520b.xml"`, whose first unescape (xmlURIUnescapeString,
     uri-2.11.9.c:1580-1625) is "a%20b.xml" — the name the open then uses. A second unescape would write "a
     b.xml". -->
  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
</xsl:stylesheet>