<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:crypto="http://exslt.org/crypto"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="crypto xt"
    extension-element-prefixes="xt">
<!-- crypto.c:749-756 is a LOG-ONLY raiser: it logs "exsltCryptoRc4DecryptFunction: Invalid UTF-8" and answers
     the empty string with NO ctxt->error and NO XSLT_STATE_STOPPED. xsltTransformError only raises the state
     OK->ERROR (xsltutils.c:770-772) and CHECK_STOPPED tests STOPPED only (xsltInternals.h:1811), so the walk
     goes ON and the LATER xt:document STILL WRITES out.xml. The judge answers rc 9, EMPTY stdout and
     files=['out.xml']; an Err unwind answered rc 10 with an extra "XPath evaluation returned no result." pair
     and NOTHING. -->
<xsl:template match="/">
  <r><xsl:value-of select="crypto:rc4_decrypt('open_sesame','ff00e7f8f9fafbfcfdfeff00112233445566778899aabbccddeeff00')"/></r>
  <xt:document href="out.xml"><d>d</d></xt:document>
</xsl:template>
</xsl:stylesheet>