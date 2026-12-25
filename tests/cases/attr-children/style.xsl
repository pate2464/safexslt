<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- attributes.c:823-833 is a LOG-ONLY raiser: it logs "xsl:attribute: Cannot add attributes to an element if
     children have been already added to the element." and RETURNS, with NO ctxt->error and NO
     XSLT_STATE_STOPPED. xsltTransformError only raises the state OK->ERROR (xsltutils.c:770-772) and
     CHECK_STOPPED tests STOPPED only (xsltInternals.h:1811), so the walk goes ON and the LATER xt:document
     STILL WRITES out.xml. The judge answers rc 9, EMPTY stdout and files=['out.xml']; an Err unwind wrote
     NOTHING. This case is an rc-parity guard only — difftest.py:231 does not compare files on a both-fail
     case, so the unit test is the real pin. -->
<xsl:template match="/">
  <r><a>text<xsl:attribute name="b">v</xsl:attribute></a>
  <xt:document href="out.xml"><d>d</d></xt:document></r>
</xsl:template>
</xsl:stylesheet>