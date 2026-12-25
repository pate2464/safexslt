<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:saxon="http://icl.com/saxon"
  xmlns:exsl="http://exslt.org/common">

  <!-- the libexslt SAXON module's runtime-compiled XPath functions (libexslt/saxon.c:74-207). `expression`
       compiles the argument string and hands back an XPATH_USERS object; `eval` evaluates it in the CALL
       SITE's context; `evaluate` is the shorthand; `systemId` is the input document's URL. -->

  <xsl:variable name="v" select="'var-value'"/>

  <xsl:template match="/">
    <out>
      <eval-of-expression><xsl:value-of select="saxon:eval(saxon:expression('1+1'))"/></eval-of-expression>
      <evaluate-shorthand><xsl:value-of select="saxon:evaluate('1+1')"/></evaluate-shorthand>
      <string-concat><xsl:value-of select="saxon:evaluate('concat(&quot;ab&quot;, 1+1)')"/></string-concat>
      <node-set-count><xsl:value-of select="saxon:evaluate('count(//item)')"/></node-set-count>
      <context-node-name>
        <xsl:for-each select="//item"><xsl:value-of select="saxon:evaluate('name(.)')"/></xsl:for-each>
      </context-node-name>
      <context-node-dot>
        <xsl:for-each select="//item"><xsl:value-of select="saxon:evaluate('.')"/></xsl:for-each>
      </context-node-dot>
      <position-in-loop>
        <xsl:for-each select="//item"><xsl:value-of select="saxon:evaluate('position()')"/></xsl:for-each>
      </position-in-loop>
      <global-variable><xsl:value-of select="saxon:evaluate('$v')"/></global-variable>
      <object-type><xsl:value-of select="exsl:object-type(saxon:expression('item'))"/></object-type>
      <available>
        <xsl:value-of select="function-available('saxon:expression')"/>
        <xsl:value-of select="function-available('saxon:eval')"/>
        <xsl:value-of select="function-available('saxon:evaluate')"/>
        <xsl:value-of select="function-available('saxon:systemId')"/>
        <xsl:value-of select="function-available('saxon:node-set')"/>
      </available>
      <!-- saxon:systemId is the INPUT document's URL; the difftest runs each side in its OWN temp copy, so
           the absolute path differs — only the stable parts (non-empty, and this case's name) can be
           compared. -->
      <systemid>
        <xsl:value-of select="string-length(saxon:systemId()) &gt; 0"/>
        <xsl:value-of select="contains(saxon:systemId(), 'saxon-expression')"/>
      </systemid>
      <nested>
        <xsl:for-each select="//item">
          <xsl:value-of select="saxon:eval(saxon:expression('concat(name(.), &quot;!&quot;)'))"/>
        </xsl:for-each>
      </nested>
    </out>
  </xsl:template>
</xsl:stylesheet>