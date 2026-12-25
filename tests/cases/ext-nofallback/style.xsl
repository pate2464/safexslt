<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- transform.c:2869-2873: an extension element (marked by extension-element-prefixes, xslt.c:4685-4699) with
     NO registered handler and NO xsl:fallback child LOGS "failed to find extension" and CARRIES ON
     (:2905-2906 goto skip_children). The pair raises the state OK->ERROR only (xsltutils.c:770-772) and
     CHECK_STOPPED tests STOPPED only (:3001), so the LATER xt:document STILL WRITES out.xml and the run fails
     at the END (transform.c:6171-6174). The judge answers rc 9, EMPTY stdout and files=['out.xml']; our Err
     unwind wrote NOTHING and dropped the context line. rc-parity guard only — difftest.py:231 does not
     compare files on a both-fail case. -->
<xsl:template match="/">
  <out><xt:unknown>own text</xt:unknown></out>
  <xt:document href="out.xml"><d>d</d></xt:document>
</xsl:template>
</xsl:stylesheet>