<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:my="my://own.uri"
  extension-element-prefixes="func"
  exclude-result-prefixes="my func">

  <!-- the import-chain func_defs merge clones the imported def AFTER the arena merge rebases it, so the call
       resolves the def's body in the PRINCIPAL doc. Before the fix the clone kept the PRE-rebase NodeId and
       the call found no func:result, answering an empty string (exit 0). -->
  <func:function name="my:imported">
    <func:result>from the imported module</func:result>
  </func:function>

</xsl:stylesheet>