<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- rejection side: the target IS sort-wrapped, but the predicate is neither the NUMBER 1.0 (:13240-13241)
       nor a bare last() (:13270-13276), so no fast path fires and CHECK_TYPE0 (:13335) rejects it. -->
  <xsl:template match="/">
    <out><xsl:value-of select="(1 + 2)[0]"/></out>
  </xsl:template>
</xsl:stylesheet>