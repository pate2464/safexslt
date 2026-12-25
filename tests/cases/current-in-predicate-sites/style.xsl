<?xml version="1.0"?>
<!-- `current()` must answer the XSLT context node (libxslt's `tctxt->node`, functions.c:1073) at EVERY
     expression-evaluation site, not the predicate candidate (libxml2's `xpctxt->node`, which
     `xmlXPathNodeSetFilter` rebinds per candidate, xpath.c:9610).

     Each sub-test below puts a `current()`-bearing predicate at a different
     site: for-each, xsl:if/@test, xsl:variable/@select, apply-templates
     /@select, an AVT, copy-of/@select, xsl:sort/@select, a NESTED predicate,
     generate-id() (which must keep answering the CANDIDATE, functions.c:722),
     a positional predicate, with-param/@select and xsl:number/@value. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<xsl:key name="byid" match="item" use="current()/@id"/>

<xsl:template match="/shop">
  <r>
    <xsl:for-each select="//item">
      <x id="{@id}">
        <!-- 1. for-each body: count() over a self-join -->
        <a><xsl:value-of select="count(//item[@cat=current()/@cat])"/></a>
        <!-- 2. xsl:if/@test -->
        <b><xsl:if test="//item[@cat=current()/@cat]">Y</xsl:if></b>
        <!-- 2b. xsl:when/@test: the filtered set is the join, so only d4 fires -->
        <b2><xsl:choose>
          <xsl:when test="//item[@cat=current()/@cat][@id='d4']">Y</xsl:when>
          <xsl:otherwise>N</xsl:otherwise>
        </xsl:choose></b2>
        <!-- 3. xsl:variable/@select -->
        <c><xsl:variable name="v" select="count(//item[@cat=current()/@cat])"/><xsl:value-of select="$v"/></c>
        <!-- 4. apply-templates/@select -->
        <d><xsl:apply-templates select="//item[@cat=current()/@cat]"/></d>
        <!-- 5. an AVT in the same body -->
        <e n="{count(//item[@cat=current()/@cat])}"/>
        <!-- 6. copy-of/@select -->
        <f><xsl:copy-of select="//item[@cat=current()/@cat]/name"/></f>
        <!-- 7. xsl:sort/@select (xsltutils.c:1078 sets ctxt->node to the list node) -->
        <g><xsl:for-each select="//item">
          <xsl:sort select="count(//item[@cat=current()/@cat])" data-type="number" order="descending"/>
          <xsl:sort select="@id"/>
          <xsl:value-of select="@id"/><xsl:text>,</xsl:text>
        </xsl:for-each></g>
        <!-- 8. NESTED predicates: the inner filter must not move current() -->
        <h><xsl:value-of select="count(//item[@id=current()/@id][@cat=current()/@cat])"/></h>
        <!-- 9. generate-id() with no arg answers the CANDIDATE (functions.c:722),
                so exactly one item matches: the XSLT context node itself -->
        <i><xsl:value-of select="//item[generate-id()=generate-id(current())]/@id"/></i>
        <!-- 10. a positional predicate applied to the filtered node-set -->
        <j><xsl:value-of select="//item[@cat=current()/@cat][2]/@id"/></j>
        <!-- 11. with-param/@select -->
        <k><xsl:call-template name="p">
          <xsl:with-param name="w" select="//item[@cat=current()/@cat]"/>
        </xsl:call-template></k>
        <!-- 12. xsl:number/@value (numbers.c:745 moves only the XPath context) -->
        <l><xsl:number value="count(//item[@cat=current()/@cat])" format="1"/></l>
        <!-- 13. key() whose `use` expression contains current() -->
        <m><xsl:value-of select="count(key('byid', current()/@id))"/></m>
      </x>
    </xsl:for-each>
  </r>
</xsl:template>

<xsl:template match="item">
  <i id="{@id}"/>
</xsl:template>

<xsl:template name="p">
  <xsl:param name="w"/>
  <w><xsl:value-of select="count($w)"/></w>
</xsl:template>

</xsl:stylesheet>