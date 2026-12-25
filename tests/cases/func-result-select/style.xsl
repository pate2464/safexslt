<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:my="my://own.uri"
  extension-element-prefixes="func">

  <!-- libexslt/functions.c:676-692 — exsltFuncResultComp precomputes the @select with xmlGetNsProp(inst,
       "select", NULL) (BINDING-LESS only) plus xsltXPathCompileFlags(style, sel, 0). That compile call raises
       NO style->errors on a broken expression (xsltutils.c:2549-2579) and :680 does not check, so EVERY
       variant below loads clean. None of these functions is ever called, so each body is only PRECOMPUTED at
       load and never instantiated. -->

  <!-- a VALID select -->
  <func:function name="my:valid">
    <func:result select="count(//a)" />
  </func:function>

  <!-- a BROKEN select: silent, the load still succeeds -->
  <func:function name="my:broken">
    <func:result select="(((" />
  </func:function>

  <!-- a PREFIXED select: xmlGetNsProp with ns=NULL does not match it -->
  <func:function name="my:prefixed">
    <func:result func:select="1" />
  </func:function>

  <!-- an EMPTY select: read as "" but the expression fails to compile -->
  <func:function name="my:empty">
    <func:result select="" />
  </func:function>

  <!-- CONTENT and no select: the runtime would build a fragment -->
  <func:function name="my:content">
    <func:result><x /></func:result>
  </func:function>

  <!-- no select and no content: the empty-string branch -->
  <func:function name="my:none">
    <func:result />
  </func:function>

  <xsl:template match="/">
    <out/>
  </xsl:template>
</xsl:stylesheet>