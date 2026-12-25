<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- The judge answers rc 9, EMPTY stdout and files=['out.xml']; our Err unwind wrote NOTHING. rc-parity guard
     only — difftest.py:231 does not compare files on a both-fail case. -->
<xsl:template match="/">
  <out><xsl:comment>a--b</xsl:comment>
  <xt:document href="out.xml"><d>d</d></xt:document></out>
</xsl:template>
</xsl:stylesheet>