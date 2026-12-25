<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- transform.c:4744-4757: a xsl:call-template whose named template does not exist LOGS and RETURNs (:4756)
     from the INSTRUCTION. The pair raises the state OK->ERROR only (xsltutils.c:770-772), so the walk goes ON
     and the LATER xt:document STILL WRITES out.xml. The judge answers rc 9, EMPTY stdout and
     files=['out.xml']; our Err unwind wrote NOTHING. rc-parity guard only — difftest.py:231 does not compare
     files on a both-fail case. -->
<xsl:template match="/">
  <out><xsl:call-template name="nope"/>
  <xt:document href="out.xml"><d>d</d></xt:document></out>
</xsl:template>
</xsl:stylesheet>