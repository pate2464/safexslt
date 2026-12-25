<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- version="5" → xsltGetHTMLIDs gives the HTML5 ids (transform.c:5593-5641):
     no public id, system "about:legacy-compat" → the dump writes a bare
     <!DOCTYPE html> (probe A2). -->
<xsl:output method="html" version="5"/>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>