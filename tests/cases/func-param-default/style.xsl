<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:f="f.uri"
  extension-element-prefixes="func">

  <func:function name="f:p">
    <xsl:param name="n" select="42"/>
    <func:result select="$n"/>
  </func:function>

  <xsl:template match="/">
    <out><xsl:value-of select="f:p()"/></out>
  </xsl:template>

</xsl:stylesheet>