<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
 xmlns:xt="http://www.jclark.com/xt" extension-element-prefixes="xt">
<xsl:template match="/">
<r><xsl:value-of select="system-property('q:nope')"/><xsl:value-of select="element-available('q:foo')"/><xsl:value-of select="function-available('q:foo')"/></r>
<xt:document href="out.xml"><d>d</d></xt:document>
</xsl:template>
</xsl:stylesheet>