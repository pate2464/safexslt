<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- A version NOT in the xsltHTMLVersions table (probe A7: "1.0") leaves the
     id pointers NULL → htmlNewDoc(NULL, NULL) → the libxml2 default doctype:
     HTML 4.0 Transitional + loose.dtd (HTMLparser.c:2511-2515). -->
<xsl:output method="html" version="1.0"/>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>