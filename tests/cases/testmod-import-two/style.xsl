<?xml version="1.0"?>
<!-- TWO imports, the main holding no extension prefix. The first import to be compiled sets the STATIC
     testStyleData and its container carries "test data"; the second hits extensions.c:2220 and carries NULL.
     At free time the chain is walked in the reverse order, so the NULL container fires :2249's "wrong data"
     (data != testStyleData) and the good one then fires :2245's "not initialized". The chain is walked so the
     LAST-imported stylesheet is freed first (measured: imp2's line prints before imp1's). probe23 H16. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:import href="imp1.xsl"/>
  <xsl:import href="imp2.xsl"/>
  <xsl:template match="/">
    <o><xsl:apply-templates select="//imp"/></o>
  </xsl:template>
</xsl:stylesheet>