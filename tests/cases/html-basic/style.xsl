<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the html save path. method="html" runs htmlSetMetaEncoding on the result (a meta charset is created as
     the FIRST child of head) and then the html dump, which indents by default (xsltutils.c:1595-1606). No
     xsl:output/@version → the DTD is unlinked → NO doctype (transform.c:5919-5934; probe A1). -->
<xsl:output method="html"/>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>