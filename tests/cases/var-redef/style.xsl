<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- variables.c:1858-1863 is a LOG-ONLY raiser: XSLT_REFACTORED is OFF (xsltInternals.h:80), so the arm IS
     live. It logs "XSLT-variable: Redefinition of variable 'v'." through xsltTransformError — which raises
     the state OK->ERROR only (xsltutils.c:770-772), with NO ctxt->error and NO XSLT_STATE_STOPPED — and then
     `return(0)`, i.e. SUCCESS. This case is an rc-parity guard only — difftest.py:231 does not compare files
     on a both-fail case, so the unit test is the real pin. -->
<xsl:template match="/">
  <xsl:variable name="v" select="1"/>
  <xsl:variable name="v" select="2"/>
  <xt:document href="out.xml"><v><xsl:value-of select="$v"/></v></xt:document>
</xsl:template>
</xsl:stylesheet>