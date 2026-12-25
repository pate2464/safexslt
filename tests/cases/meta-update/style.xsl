<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- An existing meta with http-equiv="Content-Type" AND a content attribute is
     UPDATED in place — but only when its content does not already contain the
     encoding case-insensitively (htmlSetMetaEncoding, HTMLtree.c:224-265;
     probe B4/B5). Here charset=UTF-8 vs encoding="ISO-8859-1" → a real change. -->
<xsl:output method="html" encoding="ISO-8859-1"/>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>