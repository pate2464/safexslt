<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- `//.` takes the XPATH_STREAMING road (xpath.c:14038-14106): the judge
     evaluates it as a document-order tree walk, so `<!--c-->` stays AFTER
     `<d/>`. `//node()` carries a `(`, never stream-compiles, and inverts
     c before d — the two collect the same 7-node set yet order differently. -->
<xsl:template match="/">
  <out><xsl:copy-of select="//."/></out>
</xsl:template>

</xsl:stylesheet>