<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- true() takes NO argument. libxml2's CHECK_ARITY(0) (xpathInternals.h:279-284, xpath.c:7903) raises
     XPATH_INVALID_ARITY, so xmlXPathEvalExpression returns NULL and xsltValueOf stops the transform ("XPath
     evaluation returned no result.", transform.c:4565-4569). -->
<xsl:template match="/">
  <out><xsl:value-of select="true(1)"/></out>
</xsl:template>
</xsl:stylesheet>