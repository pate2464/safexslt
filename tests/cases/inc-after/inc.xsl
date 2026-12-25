<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:my="my://own.uri"
  extension-element-prefixes="func"
  exclude-result-prefixes="my func">

  <!-- the principal's own func:function is written BEFORE the xsl:include, so it registers first and wins. -->
  <func:function name="my:f">
    <func:result>from the include</func:result>
  </func:function>

</xsl:stylesheet>