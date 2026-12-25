<?xml version="1.0"?>
<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">
<xsl:output method="xml" encoding="UTF-8"/>
  <!-- 100 nested concat levels. Compile depth 10*100 = 1000 reaches XPATH_MAX_RECURSION_DEPTH, so
       xmlXPathCompileExpr rejects (2.11.9 xpath.c:10929-10935) and libxslt's xsltValueOfComp reports 'could
       not compile select expression' -> style->errors++ fails the load (preproc.c:1248-1254). We must reject
       too, not evaluate. -->
<xsl:template match="/">
<out><xsl:value-of select='concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a","a"))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))'/></out>
</xsl:template>
</xsl:stylesheet>
