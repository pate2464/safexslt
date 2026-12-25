<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:a="urn:a" xmlns:b="urn:b" xmlns:c="urn:c"
                exclude-result-prefixes="c">
  <!-- Chained alias a->b, b->c, but prefix c is EXCLUDED from the inherited decls (tokens are PREFIXES,
       resolved via xmlSearchNs) and the LRE declares xmlns:b="urn:z" (blocks the inherited b entry). The
       re-fix: prefix a is occupied (own xmlns:a="urn:b", href urn:b != urn:c) and the href search for urn:c
       MISSES (c excluded) -> declare_new_prefix generates a_1. Expect <a_1:foo xmlns:b="urn:z"
       xmlns:a="urn:b" xmlns:a_1="urn:c"/>. -->
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="b" result-prefix="c"/>
  <xsl:template match="/">
    <a:foo xmlns:b="urn:z"/>
  </xsl:template>
</xsl:stylesheet>