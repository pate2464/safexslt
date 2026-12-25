<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a self-referential apply-templates. libxslt stops it at xsltMaxDepth = 3000 (transform.c:72, check at
       :2360) and fails; we must fail the same way instead of overflowing the stack. -->
  <xsl:template match="/">
    <xsl:apply-templates select="."/>
  </xsl:template>
</xsl:stylesheet>