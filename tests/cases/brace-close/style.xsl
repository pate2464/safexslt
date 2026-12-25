<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- templates.c:364-367 is a LOG-ONLY raiser AND a CARRY-ON: the C logs "xsltAttrTemplateValueProcessNode:
     unmatched '}'" and the scan CONTINUES, so the href the scan accumulated ("1out}") is still used and a
     LATER xt:document STILL WRITES out.xml. xsltTransformError only raises the state OK->ERROR
     (xsltutils.c:770-772) and CHECK_STOPPED tests STOPPED only (xsltInternals.h:1811), so the walk goes ON.
     The judge answers rc 9, EMPTY stdout and files=['1out}', 'out.xml']; an Err unwind wrote NOTHING. A value
     only reaches the RUNTIME scan when the STATIC read refuses it — xsltEvalStaticAttrValueTemplate returns
     NULL when the value holds a '{' (templates.c:475), so href="a}b" with no '{' never gets here (probe6 T1,
     rc 0 on both sides). This case is an rc-parity guard only — difftest.py:231 does not compare files on a
     both-fail case, so the unit test is the real pin. -->
<xsl:template match="/">
  <r><xt:document href="{1}out}">x</xt:document>
  <xt:document href="out.xml"><d>d</d></xt:document></r>
</xsl:template>
</xsl:stylesheet>