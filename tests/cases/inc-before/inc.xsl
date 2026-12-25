<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:my="my://own.uri"
  extension-element-prefixes="func"
  exclude-result-prefixes="my func">

  <!-- the INCLUDE is written BEFORE the principal's own func:function of the same name, so libxslt registers
       the INCLUDED one first (imports.c:265 parses the included root through the parent style at the
       xsl:include element's position) and it wins. -->
  <func:function name="my:f">
    <func:result>from the include</func:result>
  </func:function>

</xsl:stylesheet>