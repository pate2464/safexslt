<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:my="my://own.uri"
  extension-element-prefixes="func"
  exclude-result-prefixes="my func">

  <!-- an IMPORT and an INCLUDE both define my:f. libxslt's exsltFuncInit (functions.c:141-172) scans the
       PRINCIPAL's hash first — which holds the INCLUDED def, because an include is parsed INTO the principal
       (imports.c:265) — and only then walks xsltNextImport copying in what is NOT already present. So the
       INCLUDE wins over the IMPORT. -->
  <func:function name="my:f">
    <func:result>from the import</func:result>
  </func:function>

</xsl:stylesheet>