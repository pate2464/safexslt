<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:func="http://exslt.org/functions"
                extension-element-prefixes="func">

  <!-- verification. libxslt's contextVariable swap in exsltFuncFunctionFunction (functions.c:437-450) and the
       :725 restore in exsltFuncResultElem decide only WHERE a result fragment is registered
       (xsltRegisterLocalRVT, variables.c:159-180: onto the caller variable's fragment chain when
       contextVariable != NULL && XSLT_VAR_IN_SELECT, else onto ctxt->localRVT) — a fragment LIFETIME. This
       case pins that the omission is unobservable: a func:function whose func:result takes the CONTENT branch
       (a result-tree fragment, functions.c:769-806), called from every contextVariable state: (a) template
       body — contextVariable NULL, container -> localRVT (b) a variable's @select — IN_SELECT set (:904-905),
       container chains onto the caller variable (c) a variable's RTF body — contextVariable set (:982) but no
       IN_SELECT, container -> localRVT (d) nested calls — data->ctxtVar save/restore (:437/:450) with the
       inner call inside outer's own @select (e) a global variable's select — contextVariable NULLed (:1080)
       Every consumer reads the fragment inside its scope, so the output must be identical on both sides
       whichever chain libxslt picks. -->

  <func:function name="func:frag">
    <func:result><xsl:copy-of select="/doc/item"/></func:result>
  </func:function>

  <!-- nested: frag() called inside outer's OWN variable @select; outer's result
       then selects that RTF (the bug-213 shape one level deeper). -->
  <func:function name="func:outer">
    <xsl:variable name="inner" select="func:frag()"/>
    <func:result select="$inner"/>
  </func:function>

  <xsl:variable name="g" select="func:frag()"/>

  <xsl:template match="/">
    <r>
      <!-- (a) direct call, template body -->
      <a><xsl:value-of select="func:frag()"/></a>
      <!-- (b) call inside a variable's @select: value-of AND copy-of -->
      <b><xsl:variable name="v" select="func:frag()"/><xsl:value-of select="$v"/><xsl:text>|</xsl:text><xsl:copy-of select="$v"/></b>
      <!-- (c) call inside a variable's RTF body -->
      <c><xsl:variable name="w">W<xsl:copy-of select="func:frag()"/></xsl:variable><xsl:value-of select="$w"/></c>
      <!-- (d) nested call -->
      <d><xsl:value-of select="func:outer()"/></d>
      <!-- repeated calls under a loop: fragment registration pressure -->
      <e><xsl:for-each select="/doc/item"><xsl:value-of select="func:frag()"/><xsl:text>.</xsl:text></xsl:for-each></e>
      <!-- (e) global variable holding the fragment -->
      <f><xsl:value-of select="$g"/></f>
      <!-- (b) again in a sibling scope: a fresh fragment each time -->
      <g2><xsl:variable name="v2" select="func:frag()"/><xsl:copy-of select="$v2"/></g2>
    </r>
  </xsl:template>

</xsl:stylesheet>