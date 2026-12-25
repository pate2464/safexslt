<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:a="urn:a" xmlns:b="urn:b">
  <!-- CONTROL: single alias a->b (no chain). The re-fix resolves the binding's href urn:b through the alias
       table -> no further alias -> the re-resolution re-finds the binding decl (own xmlns:a="urn:b", href
       match) -> a NO-OP. Expect <a:foo xmlns:a="urn:b" xmlns:b="urn:b"/>. -->
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:template match="/">
    <a:foo/>
  </xsl:template>
</xsl:stylesheet>