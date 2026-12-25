<?xml version="1.0"?>
<!-- the EXSLT dynamic module's registration and dyn:evaluate. Oracle-verified against the real xsltproc
     (libxslt 1.1.45 + libxml2 2.11.9); every line below was probed before it was written. (An XML comment may
     not contain a double hyphen, so no separators here.) -->
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:dyn="http://exslt.org/dynamic">

<xsl:variable name="v" select="'var'"/>

<xsl:template match="/doc">
<result>
  <!-- dynamic.c:62-66. An EMPTY string is an empty node-set, not an error. -->
  <empty>[<xsl:value-of select="dyn:evaluate('')"/>]</empty>
  <!-- dynamic.c:79-83. The divergence from saxon:evaluate: a broken
       expression (here an unregistered function, an undefined prefix, a
       syntax error and a divide-by-zero) is a GENERIC error plus an EMPTY
       NODE-SET, so the transform keeps going and rc stays 0. -->
  <broken>[<xsl:value-of select="dyn:evaluate('bad(')"/>]</broken>
  <undefprefix>[<xsl:value-of select="dyn:evaluate('nosuch:x')"/>]</undefprefix>
  <syntax>[<xsl:value-of select="dyn:evaluate('1+')"/>]</syntax>
  <byzero>[<xsl:value-of select="dyn:evaluate('1/0')"/>]</byzero>
  <!-- dynamic.c:73 and :78. The value is pushed whatever its type. -->
  <number>[<xsl:value-of select="dyn:evaluate('1+2')"/>]</number>
  <string>[<xsl:value-of select="dyn:evaluate('&quot;hello&quot;')"/>]</string>
  <boolean>[<xsl:value-of select="dyn:evaluate('true()')"/>]</boolean>
  <count>[<xsl:value-of select="dyn:evaluate('count(//a)')"/>]</count>
  <!-- dynamic.c:73. xmlXPathEval(str, ctxt->context): the CALL SITE's
       context node, proximity position and size. -->
  <context><xsl:for-each select="a">[<xsl:value-of select="dyn:evaluate('name()')"/>|<xsl:value-of select="dyn:evaluate('position()')"/>]</xsl:for-each></context>
  <!-- The variables and the prefix resolver are the transform's. -->
  <variable>[<xsl:value-of select="dyn:evaluate('$v')"/>]</variable>
  <!-- dynamic.c:60. xmlXPathPopString casts EVERY type: a node-set argument
       uses its string-value. -->
  <nodesetarg>[<xsl:value-of select="dyn:evaluate(//a)"/>]</nodesetarg>
  <node-set-result>[<xsl:copy-of select="dyn:evaluate('*')"/>]</node-set-result>
  <for-each-result><xsl:for-each select="dyn:evaluate('*')"><xsl:value-of select="name()"/>,</xsl:for-each></for-each-result>
  <!-- Nested: the inner call answers a STRING, the outer evaluates it. -->
  <nested>[<xsl:value-of select="dyn:evaluate(dyn:evaluate('&quot;count(//a)&quot;'))"/>]</nested>
  <!-- A result tree fragment argument, cast to its string-value. -->
  <rtfarg>[<xsl:variable name="rtf"><xsl:value-of select="//a"/></xsl:variable><xsl:value-of select="dyn:evaluate($rtf)"/>]</rtfarg>
  <!-- Registration: the module puts TWO functions and NO elements in the
       tables (dynamic.c:287-296), so element-available is false. -->
  <available>[<xsl:value-of select="function-available('dyn:evaluate')"/>|<xsl:value-of select="function-available('dyn:map')"/>|<xsl:value-of select="element-available('dyn:evaluate')"/>]</available>
  <!-- dynamic.c:71 plus xpath.c:9092. A self-referential expression burns the
       recursion budget and unwinds into the empty-node-set arm: this is
       exslt/dynamic/recursion's `eval` half (oracle rc 0, empty result). -->
  <recursion><xsl:apply-templates select="e"/></recursion>
</result>
</xsl:template>

<xsl:template match="e">
<e>[<xsl:value-of select="dyn:evaluate(.)"/>]</e>
</xsl:template>

</xsl:stylesheet>