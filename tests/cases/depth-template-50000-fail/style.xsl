<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- A runaway apply-templates with the depth cap raised to 50000: the judge
       overflows its own stack there and crashes, and ours must NOT succeed
       either — the stack guard answers the depth-guard error before the
       worker stack runs out. Both sides fail, so the case passes; it pins
       that we never answer success at this cap. -->
  <xsl:template match="/">
    <xsl:apply-templates select="."/>
  </xsl:template>
</xsl:stylesheet>