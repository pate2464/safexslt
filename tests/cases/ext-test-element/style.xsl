<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:libxslt="http://xmlsoft.org/XSLT/"
                extension-element-prefixes="libxslt">
  <xsl:template match="/">
    <a><libxslt:test>content<x>deep</x></libxslt:test></a>
    <b><libxslt:test attr="v"/></b>
  </xsl:template>
</xsl:stylesheet>