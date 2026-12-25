<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:d="urn:def">

<!-- a namespace node's XPath parent is the COLLECTING element (libxml2 xmlXPathNodeSetDupNs: the duplicate's
     next = the namespace-axis context node, xpath.c:2635), not the DECLARING one. urn:def is declared on
     /d:doc but collected under /d:elem, so: - generate-id of the ns node answers d:elem's id (functions.c:765
     cur = ns->next) WITHOUT consuming a counter slot; - `..` of the ns node is d:elem (xpath.c:6399-6406).
     Oracle cases: REC/test-12.4-1, general/bug-63. -->
<xsl:template match="/">
  <r>
    <xsl:value-of select="generate-id(/d:doc/d:elem)"/>
    <xsl:text> </xsl:text>
    <xsl:value-of select="generate-id(/d:doc/d:elem/namespace::*[local-name()=''])"/>
    <xsl:text> </xsl:text>
    <xsl:value-of select="generate-id(/d:doc/d:elem/namespace::*[local-name()='']/..)"/>
    <xsl:text> </xsl:text>
    <xsl:value-of select="name(/d:doc/d:elem/namespace::*[local-name()='']/..)"/>
  </r>
</xsl:template>

</xsl:stylesheet>