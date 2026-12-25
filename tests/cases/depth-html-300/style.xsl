<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- HTML depth pin: 300 nested <div>s. The HTML parser shares the element-depth
       cap (nodePush, parser.c:1778 — 256 nodes), so both sides truncate at the
       same node and answer the same bytes; the cap lifts only under the huge
       option (that road is filed elsewhere, not this case's). -->
<xsl:template match="@*|node()"><xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy></xsl:template>
</xsl:stylesheet>
