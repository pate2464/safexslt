<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:libxslt="http://xmlsoft.org/XSLT/"
                exclude-result-prefixes="libxslt"
                extension-element-prefixes="libxslt">
  <xsl:template match="imp"><i>ONE<libxslt:test/></i></xsl:template>
</xsl:stylesheet>