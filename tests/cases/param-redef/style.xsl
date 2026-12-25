<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- param redef -->
<xsl:template match="/">
  <xsl:param name="p" select="1"/>
  <xsl:param name="p" select="2"/>
  <xt:document href="out.xml"><p><xsl:value-of select="$p"/></p></xt:document>
</xsl:template>
</xsl:stylesheet>