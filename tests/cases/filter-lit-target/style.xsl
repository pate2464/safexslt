<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- rejection side: a bare Number/Literal primary compiles to a bare XPATH_OP_VALUE (xpath.c:10059 /
       :10203), and xmlXPathCompileExpr's sort site (:10950-10957) does NOT wrap it — so the FILTER's ch1 is
       not a SORT and neither fast path (:13220/:13265) fires. The CHECK_TYPE0 at :13335 rejects it on both
       sides. -->
  <xsl:template match="/">
    <out><xsl:value-of select="(1)[1]"/></out>
  </xsl:template>
</xsl:stylesheet>