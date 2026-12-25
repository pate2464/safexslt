<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- transform.c:4165-4170: LOG AND RETURN. `goto error` lands on transform.c:4252-4253, a plain return that
     restores the insert point, and the pair only raises the state OK->ERROR (xsltutils.c:770-772), so the
     walk goes ON and the LATER xt:document STILL WRITES out.xml. preproc.c does NOT check the namespace value
     at LOAD, so the STATIC road reaches the arm too. The judge answers rc 9, EMPTY stdout and
     files=['out.xml']; an Err unwind wrote NOTHING. rc-parity guard only — difftest.py:231 does not compare
     files on a both-fail case. -->
<xsl:template match="/">
  <out><xsl:element name="foo" namespace="http://www.w3.org/2000/xmlns/"/><s/>
  <xt:document href="out.xml"><d>d</d></xt:document></out>
</xsl:template>
</xsl:stylesheet>