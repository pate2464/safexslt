<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:a="urn:a" xmlns:b="urn:b" xmlns:c="urn:c">
  <!-- CHAINED alias a->b, b->c. The binding step maps the LRE's href urn:a to urn:b (decl xmlns:a="urn:b");
       the inherited block adds xmlns:b="urn:c" + xmlns:c="urn:c". The re-fix re-resolves the copy's binding
       (href urn:b) through the alias table AGAIN: urn:b -> urn:c, so the prefix a is occupied and the href
       search finds the inherited xmlns:b="urn:c" -> rebind to prefix b. Expect <b:foo .../>. -->
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="b" result-prefix="c"/>
  <xsl:template match="/">
    <a:foo/>
  </xsl:template>
</xsl:stylesheet>