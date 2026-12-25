<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:f="f.uri"
  xmlns:g="g.uri"
  extension-element-prefixes="func">

  <!-- the DEFINITION table only. A `func:function` becomes a registered XPath function at TRANSFORM time
       (exsltFuncInit, libexslt/functions.c:141-172 → xsltRegisterExtFunction :78), so function-available()
       answers true for it. `result` is a module ELEMENT (functions.c:833) → element-available() true;
       `function` is a TOP-LEVEL element (:830) → FALSE. -->
  <func:function name="f:total">
    <xsl:param name="n1" select="0"/>
    <xsl:param name="n2" select="0"/>
    <func:result select="$n1+$n2"/>
  </func:function>

  <!-- No children at all: `func->content` stays NULL (functions.c:538). -->
  <func:function name="f:no-children"/>

  <!-- A second URI, so the key is (href, local name) and not the name alone. -->
  <func:function name="g:other">
    <xsl:param name="p"/>
    <func:result select="$p"/>
  </func:function>

  <xsl:template match="/">
    <out>
      avail-total:<xsl:value-of select="function-available('f:total')"/>
      avail-nochildren:<xsl:value-of select="function-available('f:no-children')"/>
      avail-other:<xsl:value-of select="function-available('g:other')"/>
      avail-jabber:<xsl:value-of select="function-available('f:jabberwocky')"/>
      avail-gnone:<xsl:value-of select="function-available('g:none')"/>
      avail-bare:<xsl:value-of select="function-available('bare')"/>
      elem-result:<xsl:value-of select="element-available('func:result')"/>
      elem-function:<xsl:value-of select="element-available('func:function')"/>
      elem-jeni:<xsl:value-of select="element-available('func:jeni-tennison')"/>
    </out>
  </xsl:template>
</xsl:stylesheet>