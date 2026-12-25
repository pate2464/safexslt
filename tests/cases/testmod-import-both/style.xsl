<?xml version="1.0"?>
<!-- the TEST module across an IMPORT chain. The main stylesheet AND the import both declare
     `extension-element-prefixes`, so the import's compile-time module init hits extensions.c:2220's "already
     initialized" (testStyleData is a STATIC global the main style already set) and its container carries a
     NULL extData — which then makes :2249's "wrong data" fire at free time. Both are ctxt = NULL, so they
     raise NO state: rc, stdout and the file are unaffected (probe23 H6/H16). -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:libxslt="http://xmlsoft.org/XSLT/"
                exclude-result-prefixes="libxslt"
                extension-element-prefixes="libxslt">
  <xsl:import href="imp.xsl"/>
  <xsl:template match="/">
    <!-- match="/" makes the context node the DOCUMENT node, so the step has to
         be //imp: select="imp" selects nothing and the import's template never
         runs (probe23's first run proved that — both sides said <o/>). -->
    <o><xsl:apply-templates select="//imp"/></o>
  </xsl:template>
</xsl:stylesheet>