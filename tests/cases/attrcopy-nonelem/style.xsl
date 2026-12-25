<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- transform.c:1167-1171: the top-level insert is the result ROOT (a non-element), so the attribute copy
     LOGS "Cannot add an attribute node to a non-element node." and RETURNs (:1170). The pair raises the state
     OK->ERROR only (xsltutils.c:770-772), so the walk goes ON and the LATER xt:document STILL WRITES out.xml.
     The judge answers rc 9, EMPTY stdout and files=['out.xml']; our Err unwind wrote NOTHING. rc-parity guard
     only — difftest.py:231 does not compare files on a both-fail case; the unit tests are the real pin. -->
<xsl:template match="/">
  <xsl:copy-of select="r/a/@*"/>
  <xt:document href="out.xml"><d>d</d></xt:document>
</xsl:template>
</xsl:stylesheet>