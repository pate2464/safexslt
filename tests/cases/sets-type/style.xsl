<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:sets="http://exslt.org/sets"
  exclude-result-prefixes="sets">

  <!-- pin: sets.c pops through `xmlXPathPopNodeSet`, which fails with `xmlXPathSetTypeError` (2.11.9
       xpath.c:2989) — a PRINTING road, so the judge emits `XPath error : Invalid type` before the `runtime
       error:` pair. Both sides FAIL (rc 10); the case pins that we fail the same way and that the shared
       [`pop_node_set`] helper raises the ENGINE twin. -->
  <xsl:template match="/">
    <out><xsl:value-of select="sets:difference(1, //a)"/></out>
  </xsl:template>

</xsl:stylesheet>