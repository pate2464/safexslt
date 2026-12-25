<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:math="http://exslt.org/math"
  exclude-result-prefixes="math">

  <!-- pin, the UPPER half of the split: `math:max` at the wrong arity raises through `xmlXPathSetArityError`
       (math.c:129-132), so the judge prints `XPath error : Invalid number of arguments`. `math:min`
       (math.c:61-65) assigns `ctxt->error` DIRECTLY and prints NO table line — see math-min-arity. Both sides
       FAIL (rc 10). -->
  <xsl:template match="/">
    <out><xsl:value-of select="math:max(1, 2)"/></out>
  </xsl:template>

</xsl:stylesheet>