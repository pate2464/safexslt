<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:my="my://own.uri"
  extension-element-prefixes="func"
  exclude-result-prefixes="my func">

  <!-- TWO func:function of the SAME (uri, name) in ONE document. libxslt's xmlHashAddEntry2 refuses the
       second and prints "Failed to register function" + style->errors++ (functions.c:570-576), but `errors`
       is never read, so the load SUCCEEDS and the FIRST def answers the call. -->
  <func:function name="my:f">
    <func:result>first</func:result>
  </func:function>
  <func:function name="my:f">
    <func:result>second</func:result>
  </func:function>

  <xsl:template match="/">
    <out><xsl:value-of select="my:f()"/></out>
  </xsl:template>

</xsl:stylesheet>