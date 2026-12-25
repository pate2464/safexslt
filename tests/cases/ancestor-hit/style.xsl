<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:a="urn:a" xmlns:b="urn:b" xmlns:c="urn:c"
                exclude-result-prefixes="a">
  <!-- Ancestor-hit in the href search. Prefix a is EXCLUDED from inheritance, so <out> carries only
       xmlns:b="urn:c" + xmlns:c="urn:c" (aliased inherited). The inner <a:foo/> binding adds its OWN
       xmlns:a="urn:b" (no in-scope a). The re-fix: prefix a is occupied (own xmlns:a="urn:b") -> the href
       search for urn:c walks UP and hits <out>'s xmlns:b="urn:c" -> rebind to prefix b. Expect <out
       ...><b:foo xmlns:a="urn:b"/></out>. -->
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="b" result-prefix="c"/>
  <xsl:template match="/">
    <out><xsl:apply-templates select="r/c"/></out>
  </xsl:template>
  <xsl:template match="c">
    <a:foo/>
  </xsl:template>
</xsl:stylesheet>