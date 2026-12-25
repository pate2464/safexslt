<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:func="http://exslt.org/functions"
                extension-element-prefixes="func">

  <!-- bug-178: an EMPTY xsl:text is the definition's first child, so the
       load-time xsltParseTemplateContent move (functions.c:528) leaves the
       body with just the func:result. Without the move the xsl:text element
       survives into the body and the call fails. -->
  <func:function name="func:empty-text">
    <xsl:text/>
    <func:result select="'ok'"/>
  </func:function>

  <!-- bug-213: the result selects a body variable whose value is a result
       tree fragment. libxslt flags it XSLT_RVT_FUNC_RESULT (functions.c:768)
       so the function's own scope exit does not release it. -->
  <func:function name="func:rtf">
    <xsl:variable name="v"><xsl:text>frag</xsl:text></xsl:variable>
    <func:result select="$v"/>
  </func:function>

  <!-- A param BEFORE a moved text node: the leading-param walk
       (functions.c:539-543) must still see the param, and the text node
       takes the param's slot. -->
  <func:function name="func:param-first">
    <xsl:param name="p" select="'P'"/>
    <xsl:text/>
    <func:result select="concat($p, '!')"/>
  </func:function>

  <xsl:template match="/">
    <r>
      <a><xsl:value-of select="func:empty-text()"/></a>
      <b><xsl:value-of select="func:rtf()"/></b>
      <c><xsl:value-of select="func:param-first('Q')"/></c>
    </r>
  </xsl:template>

</xsl:stylesheet>