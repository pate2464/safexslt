<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:my="my://own.uri"
  extension-element-prefixes="func">

  <!-- the `func` extension token lives ONLY in this imported root. libxslt parses an imported document as its
       OWN style (xslt.c:6565 xsltParseStylesheetImportedDoc -> xsltNewStylesheetInternal, whose nsDefs start
       empty at xslt.c:776), so the tokens registered HERE mark the elements of THIS document — the
       `func:result` below is an extension element even though the principal declares no token at all (the
       shape of exslt/functions function.7 and general/bug-137). Before the fix the runtime dispatch read the
       PRINCIPAL's table, found no token, took the literal-result arm and the call failed. -->
  <func:function name="my:imported">
    <func:result select="'from the import'"/>
  </func:function>

</xsl:stylesheet>