<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- attributes.c:1170-1175 (xsltApplyAttributeSet) LOGS AND RETURNS: "The name ':x' in use-attribute-sets is
     not a valid QName." with NO ctxt->error and NO XSLT_STATE_STOPPED, so xsltTransformError raises the state
     OK->ERROR only (xsltutils.c:770-772) and CHECK_STOPPED tests STOPPED only (xsltInternals.h:1811) — the
     walk goes ON and the LATER xt:document STILL WRITES out.xml. The `return` stops the LIST, not the walk.
     The judge answers rc 9, EMPTY stdout and files=['out.xml']; an Err unwind wrote NOTHING. rc-parity guard
     only — difftest.py:231 does not compare files on a both-fail case, so the unit test is the real pin. -->
<xsl:template match="/">
  <r><xsl:element name="e" use-attribute-sets=":x"><k>1</k></xsl:element>
  <xt:document href="out.xml"><d>d</d></xt:document></r>
</xsl:template>
</xsl:stylesheet>