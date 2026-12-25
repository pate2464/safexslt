<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:ex="http://exslt.org/common"
  exclude-result-prefixes="ex">

  <!-- pin: `ex:object-type` (common.c:64-103) raises its arity error through `xmlXPathSetArityError`
       (common.c:68-71), so the judge prints `XPath error : Invalid number of arguments`. Note this is a
       DIFFERENT function from libxslt's own `lx:node-set`, whose two arms assign `ctxt->error` directly and
       print nothing — the two live in the same registry under different URIs. Both sides FAIL (rc 10). -->
  <xsl:template match="/">
    <out><xsl:value-of select="ex:object-type()"/></out>
  </xsl:template>

</xsl:stylesheet>