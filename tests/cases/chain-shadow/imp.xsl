<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:my="my://own.uri"
  extension-element-prefixes="func"
  exclude-result-prefixes="my func">

  <!-- the imported style's INCLUDED definition collides with the PRINCIPAL's own one. That is NOT a compile
       error — the imported style is its own style with its own hash (xslt.c:6594 xsltParseStylesheetUser
       checks only THAT style's errors) — and at transform time exsltFuncRegisterImportFunc
       (functions.c:100-118) skips it because the principal's key is taken. So the PRINCIPAL wins. -->
  <xsl:include href="impinc.xsl"/>

</xsl:stylesheet>