<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- transform.c:4186-4199 is the xsl:element twin of attributes.c:947: a LOG-ONLY raiser that FALLS THROUGH
     with nsName STILL NULL, so the element is created binding-less. NOTE the shape: a STATIC unbound prefix
     never reaches the arm — preproc.c catches it at LOAD (rc 5, probe5 E3) — so only a DYNAMIC name does.
     xsltTransformError raises the state OK->ERROR only (xsltutils.c:770-772), so the walk goes ON and the
     LATER xt:document STILL WRITES out.xml. The judge answers rc 9, EMPTY stdout and files=['out.xml']; an
     Err unwind wrote NOTHING. rc-parity guard only — difftest.py:231 does not compare files on a both-fail
     case. -->
<xsl:template match="/">
  <out><xsl:element name="{'zz:b'}"><k>1</k></xsl:element>
  <xt:document href="out.xml"><d>d</d></xt:document></out>
</xsl:template>
</xsl:stylesheet>