<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    xmlns:p="urn:p"
    exclude-result-prefixes="xt p"
    extension-element-prefixes="xt">
<!-- transform.c:5911-5983: the TOP-LEVEL method dispatch runs BEFORE the transform. The pair carries its
     `runtime error: file <input url>` context line (xsltutils.c:780, node = the INPUT DOCUMENT at :688-692).
     rc-parity guard only — difftest.py:231 does not compare files on a both-fail case; the unit test
     `an_unsupported_method_writes_no_file_at_all` is the real pin. -->
<xsl:output method="p:bogus"/>
<xsl:template match="/">
  <out>
    <xt:document href="bad.xml" method="p:bar">
      <xt:document href="inner.xml"><d>i</d></xt:document>
    </xt:document>
    <xt:document href="out.xml"><d>d</d></xt:document>
  </out>
</xsl:template>
</xsl:stylesheet>