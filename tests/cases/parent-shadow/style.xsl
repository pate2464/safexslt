<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:a="urn:a" xmlns:b="urn:b" xmlns:c="urn:c">
  <!-- PARENT-path re-fix. Template "/" emits <out> (first level, gets the aliased inherited decls) then
       apply-templates to a template whose LRE <a:foo/> is FIRST level with insert = the <out> copy (an
       element). The re-fix on the inner copy: prefix a is in scope (<out>'s xmlns:a="urn:b") with href urn:b
       != urn:c, the copy has no attributes yet (they are copied AFTER the inherited block) -> the
       attribute-prefix check is dead -> xmlNewNs shadows the prefix on the inner element. Expect <out
       ...><a:foo xmlns:a="urn:c"/></out>. -->
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="b" result-prefix="c"/>
  <xsl:template match="/">
    <out><xsl:apply-templates select="r/c"/></out>
  </xsl:template>
  <xsl:template match="c">
    <a:foo/>
  </xsl:template>
</xsl:stylesheet>