<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- TWO bad selects. libxslt's `style->errors++` arms do not stop the precompute walk (preproc.c:2191-2360
       discards every comp return value), so the judge prints BOTH `XPath error :` blocks and BOTH pairs, and
       only then rejects the load (xslt.c:6715). Ours used to stop at the first. Stderr-only, so this case
       locks the observable half: the load still FAILS (rc 5) with an EMPTY stdout. -->
  <xsl:template match="/">
    <out><xsl:value-of select="1+"/><xsl:value-of select="a b"/></out>
  </xsl:template>
</xsl:stylesheet>