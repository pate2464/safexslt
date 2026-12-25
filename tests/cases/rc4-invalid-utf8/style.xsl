<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:crypto="http://exslt.org/crypto"
    exclude-result-prefixes="crypto">
<xsl:output indent="yes"/>
<!-- crypto.c:749-756 — the decrypted plaintext is checked with xmlCheckUTF8; a
     failure logs "exsltCryptoRc4DecryptFunction: Invalid UTF-8" and answers the
     EMPTY string. It does NOT set STOPPED, so the state stays ERROR and the
     result is still nulled: probed rc 9, no result. -->
<xsl:template match="/">
  <r><xsl:value-of select="crypto:rc4_decrypt('open_sesame','ff00e7f8f9fafbfcfdfeff00112233445566778899aabbccddeeff00')"/></r>
</xsl:template>
</xsl:stylesheet>