<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- Probe P14: NOCDATA merges a CDATA child into text at parse time, so the
     marking loop (xslt.c:4977) sees a text node and marks it. -->
<xsl:template match="/">
  <out><xsl:text disable-output-escaping="yes"><![CDATA[<]]></xsl:text></out>
</xsl:template>

</xsl:stylesheet>