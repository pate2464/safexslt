<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:a="urn:a" xmlns:b="urn:b">
  <!-- Chained alias to the #default SENTINEL: a->b, b->#default (no default ns in scope). The re-fix resolves
       the binding's href urn:b through the alias table -> UNDEFINED_DEFAULT_NS sentinel -> the undeclare
       path, which always returns NULL, so the copy ends up UNBOUND (the inherited decl xmlns:a="urn:b" stays,
       the element carries no prefix). Expect <foo xmlns:a="urn:b"/>. -->
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="b" result-prefix="#default"/>
  <xsl:template match="/">
    <a:foo/>
  </xsl:template>
</xsl:stylesheet>