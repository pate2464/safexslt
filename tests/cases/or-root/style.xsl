<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- `//.|//d` — both alternatives are root-kind and stream-compile; the `//.`
     branch's ANY_NODE step matches every node, so the union is the full
     document-order walk (the `//d` branch adds only a subset). -->
<xsl:template match="/">
  <out><xsl:copy-of select="//.|//d"/></out>
</xsl:template>

</xsl:stylesheet>