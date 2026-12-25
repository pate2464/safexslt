<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  extension-element-prefixes="func">

  <!-- libexslt/functions.c:528 — exsltFuncFunctionComp calls xsltParseTemplateContent(style, inst) on the
       func:function element, so the BODY is precomputed at load time. A broken @select inside the body is
       style->errors++ → the stylesheet load FAILS, even though the function is never called and the body is
       never instantiated. -->
  <func:function name="my:f">
    <xsl:variable name="v" select="[[[" />
    <func:result select="$v" />
  </func:function>

  <xsl:template match="/">
    <out/>
  </xsl:template>
</xsl:stylesheet>