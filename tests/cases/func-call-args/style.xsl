<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:f="f.uri"
  extension-element-prefixes="func">

  <!-- the caller's PASSED arguments. libxslt pops them off the XPath stack in REVERSE (:393-395) into args[i]
       and writes them OVER each leading xsl:param's default (:421-426), walking the param chain in
       DECLARATION order (:402-406) — so argument i lands on param i. Before the fix the defaults won and
       every argument was dropped (f:cut(3) answered ""). -->
  <func:function name="f:cut">
    <xsl:param name="size"/>
    <func:result select="substring('Hello',1,$size)"/>
  </func:function>

  <!-- a param with NO default at all, and a second param that keeps its default -->
  <func:function name="f:two">
    <xsl:param name="a"/>
    <xsl:param name="b" select="'B'"/>
    <func:result select="concat($a, $b)"/>
  </func:function>

  <!-- the default is evaluated EVEN when an argument is passed, then overwritten -->
  <func:function name="f:over">
    <xsl:param name="n" select="42"/>
    <func:result select="$n"/>
  </func:function>

  <!-- a nested call: the inner argument is positional too -->
  <func:function name="f:nest">
    <xsl:param name="x"/>
    <func:result select="concat($x, f:over(7))"/>
  </func:function>

  <xsl:template match="/">
    <out>
      <a><xsl:value-of select="f:cut(3)"/></a>
      <b><xsl:value-of select="f:two('x')"/></b>
      <c><xsl:value-of select="f:two('x', 'y')"/></c>
      <d><xsl:value-of select="f:over(7)"/></d>
      <e><xsl:value-of select="f:nest('n')"/></e>
      <h><xsl:value-of select="f:over()"/></h>
    </out>
  </xsl:template>

</xsl:stylesheet>