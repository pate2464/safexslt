<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the RAW name is the fallback. options.json runs `-o "a%3Cb.xml"`: the unescaped candidate "a<b.xml"
     cannot be opened on Windows, so the open falls back to the raw name (xmlIO-2.11.9.c:2696-2727) and
     "a%3Cb.xml" is written. Both sides SUCCEED, so the case compares the file, not the failure. -->
  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
</xsl:stylesheet>