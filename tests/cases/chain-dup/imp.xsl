<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:my="my://own.uri"
  extension-element-prefixes="func"
  exclude-result-prefixes="my func">

  <!-- an IMPORTED style is parsed as a style of its own (xslt.c:6565 xsltParseStylesheetImportedDoc →
       xsltParseStylesheetUser), and its xsl:include folds into IT. So its own definition colliding with the
       included one sets THAT style's errors → xslt.c:6715 returns -1 → xsltParseStylesheetImport gets NULL
       (imports.c:170-176) → the load fails. The PRINCIPAL's own definition of the same key would NOT collide:
       the imported style holds its own hash (probe own/imp-inc). -->
  <func:function name="my:f">
    <func:result>from the imported style</func:result>
  </func:function>

  <xsl:include href="impinc.xsl"/>

</xsl:stylesheet>