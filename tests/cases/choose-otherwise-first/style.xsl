<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- transform.c:5163-5167: xsl:choose whose FIRST child is not an xsl:when. LIVE because XSLT_REFACTORED is
     OFF (xsltInternals.h:80 — the #define is commented out), so the content model IS checked at transform
     time. LOG and RETURN (:5166) from the INSTRUCTION, so the walk goes ON and the LATER xt:document STILL
     WRITES out.xml, while a write INSIDE the choose never runs. The judge answers rc 9, EMPTY stdout and
     files=['out.xml']; our Err unwind wrote NOTHING. rc-parity guard only — difftest.py:231 does not compare
     files on a both-fail case. -->
<xsl:template match="/">
  <out><xsl:choose><xsl:otherwise><o>never</o></xsl:otherwise></xsl:choose>
  <xt:document href="out.xml"><d>d</d></xt:document></out>
</xsl:template>
</xsl:stylesheet>