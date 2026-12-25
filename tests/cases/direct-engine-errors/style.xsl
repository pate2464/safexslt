<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- probes D9-D13: the DIRECT path swallows the XPath ENGINE's own failures (pattern.c:572-576 → -1, the
       walk continues): an unknown function, a core-function arity error, unparsed-entity-uri()'s arity
       (functions.c:579-584 raises xsltGenericError to stderr ONLY, NOT xsltTransformError) and an unbound
       prefix. None of them fails the transform, so the plain template wins. -->
  <xsl:template match="/"><r><xsl:apply-templates select="//a"/></r></xsl:template>
  <xsl:template match="a[nosuchfn()][1]">H1</xsl:template>
  <xsl:template match="a[substring('ab')][1]">H2</xsl:template>
  <xsl:template match="a[unparsed-entity-uri()][1]">H3</xsl:template>
  <xsl:template match="a[q:zz][1]">H4</xsl:template>
  <xsl:template match="a">PLAIN</xsl:template>
</xsl:stylesheet>