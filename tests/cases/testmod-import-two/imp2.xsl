<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:libxslt="http://xmlsoft.org/XSLT/"
                exclude-result-prefixes="libxslt"
                extension-element-prefixes="libxslt">
  <!-- imported LAST, so its template wins the match and its compile-time module
       init is the one that hits :2220 (testStyleData already set). -->
  <xsl:template match="imp"><j>TWO<libxslt:test/></j></xsl:template>
</xsl:stylesheet>