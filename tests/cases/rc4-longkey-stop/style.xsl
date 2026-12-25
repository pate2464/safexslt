<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:crypto="http://exslt.org/crypto"
    exclude-result-prefixes="crypto">
<xsl:output indent="yes"/>
<!-- crypto.c:620-626 (encrypt) / :716-722 (decrypt) — the key-length arm logs its OWN pair through
     xsltTransformError with tctxt->inst as the node, sets XSLT_STATE_STOPPED (:623/:719) and answers the
     EMPTY STRING (:624/:720). The XPath evaluation therefore SUCCEEDS, so the value-of site logs NOTHING
     beside it — no "XPath evaluation returned no result." line. The STOPPED state then skips the REST of the
     body (transform.c:3001, the loop's `skip_children:`), so the second value-of never runs and its "Variable
     ... has not been declared." pair never reaches stderr either. -->
<xsl:template match="/">
  <r>
    <a><xsl:value-of select="crypto:rc4_encrypt(/doc/long, 'data')"/></a>
    <b><xsl:value-of select="$undeclared"/></b>
  </r>
</xsl:template>
</xsl:stylesheet>