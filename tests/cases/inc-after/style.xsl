<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:my="my://own.uri"
  extension-element-prefixes="func"
  exclude-result-prefixes="my func">

  <func:function name="my:f">
    <func:result>from the principal</func:result>
  </func:function>

  <xsl:include href="inc.xsl"/>

  <xsl:template match="/">
    <out><xsl:value-of select="my:f()"/></out>
  </xsl:template>

</xsl:stylesheet>