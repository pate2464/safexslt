<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
 xmlns:xt="http://www.jclark.com/xt" extension-element-prefixes="xt">
<xsl:template match="/">
<xt:document href="http://127.0.0.1:1/o.xml"><d>x</d></xt:document>
<xt:document href="out.xml"><d>d</d></xt:document>
</xsl:template>
</xsl:stylesheet>