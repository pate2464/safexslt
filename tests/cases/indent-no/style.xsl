<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- The html path indents BY DEFAULT (xsltutils.c:1598: indent==-1 → 1), but
     indent="no" → 0 → a FLAT dump; only the trailing document newline stays
     (probe C1). -->
<xsl:output method="html" indent="no"/>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>