<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- attributes.c:947 is the same LOG-ONLY class and FALLS THROUGH with nsName STILL NULL, so the attribute is
     created binding-less. NOTE the shape: a STATIC unbound prefix never reaches the arm — preproc.c catches
     it at LOAD (rc 5 "compilation error … The prefixed QName"), so only a DYNAMIC name does.
     xsltTransformError raises the state OK->ERROR only (xsltutils.c:770-772), so the walk goes ON and the
     LATER xt:document STILL WRITES out.xml. The judge answers rc 9, EMPTY stdout and files=['out.xml']; an
     Err unwind wrote NOTHING. rc-parity guard only — difftest.py:231 does not compare files on a both-fail
     case. -->
<xsl:template match="/">
  <r><a><xsl:attribute name="{'zz:b'}">v</xsl:attribute>text</a>
  <xt:document href="out.xml"><d>d</d></xt:document></r>
</xsl:template>
</xsl:stylesheet>