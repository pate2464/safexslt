<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- rejection side: the second predicate's FILTER op has ch1 = the FIRST FILTER, so its "()[1]" fast path
       (:13231-13232, XP_OPTIMIZED_FILTER_FIRST at :90) routes through xmlXPathCompOpEvalFilterFirst (:12836)
       — which has no escape from its own CHECK_TYPE0 (:12914) unless ITS child predicate is a bare last().
       "((1 + 2)[last()])[1]" is that escape and answers 3. -->
  <xsl:template match="/">
    <out><xsl:value-of select="(1 + 2)[1][1]"/></out>
  </xsl:template>
</xsl:stylesheet>