<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- attributes.c:922-927, the twin the scan's GOTO label left behind: LOG AND RETURN (`goto error` lands on
     attributes.c:1101-1102, a plain return), so the walk goes ON and the LATER xt:document STILL WRITES
     out.xml. The judge answers rc 9, EMPTY stdout and files=['out.xml']; an Err unwind wrote NOTHING.
     rc-parity guard only — difftest.py:231 does not compare files on a both-fail case. -->
<xsl:template match="/">
  <out><r><xsl:attribute name="a" namespace="http://www.w3.org/2000/xmlns/">v</xsl:attribute></r>
  <xt:document href="out.xml"><d>d</d></xt:document></out>
</xsl:template>
</xsl:stylesheet>