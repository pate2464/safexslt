<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:crypto="http://exslt.org/crypto"
    exclude-result-prefixes="crypto">
<xsl:output indent="yes"/>
<!-- crypto.c:620-626 — a key LONGER than RC4_KEY_LENGTH (128) is logged
     "exsltCryptoRc4EncryptFunction: key size too long or key broken", sets
     XSLT_STATE_STOPPED and answers the empty string: rc 10, no result. Probed.
     A key of EXACTLY 128 bytes is accepted (the judge ran both in one sheet). -->
<xsl:template match="/">
  <r><xsl:value-of select="crypto:rc4_encrypt(/doc/long, 'data')"/></r>
</xsl:template>
</xsl:stylesheet>