<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:crypto="http://exslt.org/crypto"
    exclude-result-prefixes="crypto">
<xsl:output indent="yes"/>
<!-- A SECOND argument is accepted by exsltCryptoPopString (crypto.c:462-464)
     but never popped (:467), so the object stays on libxml2's value stack and
     the expression ends with valueNr != 1 -> XPATH_STACK_ERROR
     (xpath.c:11942-11944). BOTH sides fail here; the lock is that we fail too.
     The bare two-arg call and the one wrapped in concat() behave the same
     (probe target/probe-m34d/leftover.xsl), so this shape needs no variant. -->
<xsl:template match="/">
  <r><xsl:value-of select="crypto:md5('abc', 'ignored')"/></r>
</xsl:template>
</xsl:stylesheet>