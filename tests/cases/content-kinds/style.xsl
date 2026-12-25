<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:func="http://exslt.org/functions"
                xmlns:exsl="http://exslt.org/common"
                extension-element-prefixes="func exsl">

  <!-- verification. libxslt's exsltFuncResultElem CONTENT branch (functions.c:769-806) swaps ONLY
       ctxt->insert (:789-793) and leaves ctxt->output on the caller's result tree, while the variable RTF
       path swaps BOTH (variables.c:974-980). Every read of ctxt->output in libxslt is a node-creation
       DOCUMENT pointer — templates.c:232, transform.c:928/ 1050 (CDATA), :4036 (text), :4120/:4122 (element),
       :1346/:1683/:2488 (the copy->doc fixup) — so the two differ only in which document OWNS the fragment's
       nodes. This case drives the CONTENT branch through every one of those creation sites and through every
       consumer of the result, and pins that the serialized output is identical either way. -->

  <func:function name="func:kinds">
    <func:result>
      <!-- text (transform.c:4036) -->
      TEXT<!-- a comment: preprocessing decides whether it survives -->
      <!-- CDATA via a copy (transform.c:928/1050) -->
      <xsl:copy-of select="/doc/cdata"/>
      <!-- element with a namespace declaration (transform.c:4119-4122) -->
      <x:el a="1" xmlns:x="urn:x">attr-value</x:el>
      <!-- element with an AVT name -->
      <xsl:element name="{/doc/name}">
        <xsl:attribute name="dyn">2</xsl:attribute>
      </xsl:element>
      <!-- a processing instruction -->
      <?pi data?>
      <!-- nested call: the inner result is itself a CONTENT fragment -->
      <nested><xsl:value-of select="func:inner()"/></nested>
      <!-- a copy of a subtree (transform.c:1346/1683/2488 copy->doc) -->
      <xsl:copy-of select="/doc/item[2]"/>
    </func:result>
  </func:function>

  <func:function name="func:inner">
    <func:result>INNER<xsl:text>!</xsl:text></func:result>
  </func:function>

  <xsl:template match="/">
    <r>
      <!-- value-of: string conversion of the fragment -->
      <a><xsl:value-of select="func:kinds()"/></a>
      <!-- copy-of: the fragment's nodes are copied into the result tree -->
      <b><xsl:copy-of select="func:kinds()"/></b>
      <!-- a variable's @select holds the fragment, read by value-of and copy-of -->
      <c><xsl:variable name="v" select="func:kinds()"/><xsl:value-of select="$v"/><xsl:text>|</xsl:text><xsl:copy-of select="$v"/></c>
      <!-- exsl:node-set turns it into a node-set -->
      <d><xsl:for-each select="exsl:node-set(func:kinds())/*"><xsl:value-of select="name()"/><xsl:text>,</xsl:text></xsl:for-each></d>
      <!-- the fragment CONVERTED first: a path step straight on a CONTENT-
           branch RTF is rejected on BOTH sides (own/rtf-path pins that
           shape), so exsl:node-set is the form that answers -->
      <e><xsl:for-each select="exsl:node-set(func:kinds())/*"><xsl:value-of select="name()"/><xsl:text>,</xsl:text></xsl:for-each></e>
      <!-- a predicate over the converted fragment -->
      <f><xsl:value-of select="exsl:node-set(func:kinds())//*[contains(@a,'1')]/@a"/></f>
      <g><xsl:value-of select="func:kinds()"/></g>
    </r>
  </xsl:template>

</xsl:stylesheet>