<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:date="http://exslt.org/dates-and-times"
  exclude-result-prefixes="date">

  <!-- pin: `date:sum` (date.c:2840-2919) checks the arity at :2849 through `xmlXPathSetArityError` and pops
       through `xmlXPathPopNodeSet` (:2862 → xpath.c:2989 `xmlXPathSetTypeError`), both printing roads. A
       NUMBER argument therefore prints `XPath error : Invalid type`. Both sides FAIL (rc 10); the
       0/1-argument date arms (`date_fn1`) and the six arithmetic arms are the same road. -->
  <xsl:template match="/">
    <out><xsl:value-of select="date:sum(1)"/></out>
  </xsl:template>

</xsl:stylesheet>