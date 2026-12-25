<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:sets="http://exslt.org/sets"
  exclude-result-prefixes="sets">

  <!-- pin: all six sets functions check nargs BEFORE popping and raise through `xmlXPathSetArityError`
       (sets.c:26/61/98/140/174/219), so the judge prints `XPath error : Invalid number of arguments`. Both
       sides FAIL (rc 10). -->
  <xsl:template match="/">
    <out><xsl:value-of select="sets:distinct(//a, 1)"/></out>
  </xsl:template>

</xsl:stylesheet>