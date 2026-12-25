<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- CONSECUTIVE predicates select the DIRECT whole-document re-evaluation (pattern.c:454-470 / :523-619).
       key()'s arity error raises xsltTransformError → state=ERROR (xsltutils.c:770-772) → the result is
       nulled at transform.c:6172-6175, so the oracle FAILS even though xsltTestCompMatchDirect returns -1. -->
  <xsl:key name="k" match="a" use="@id"/>
  <xsl:template match="/"><r><xsl:apply-templates select="//a"/></r></xsl:template>
  <xsl:template match="a[key()][1]">DIRECT</xsl:template>
  <xsl:template match="a">PLAIN</xsl:template>
</xsl:stylesheet>