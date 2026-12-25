<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- variables.c:1495-1501 is a LOG-ONLY raiser: `-param '{foo'` has a '{' with no '}', so the arm logs "user
     param : malformed parameter name : {foo" through xsltTransformError — which raises the state OK->ERROR
     only (xsltutils.c:770-772), with NO ctxt->error and NO XSLT_STATE_STOPPED — and then CARRIES ON with the
     RAW name (brace INCLUDED) and href NULL. Our Err unwind wrote NOTHING and dropped the context line. This
     case is an rc-parity guard only — difftest.py:231 does not compare files on a both-fail case, so the unit
     test is the real pin. -->
<xsl:template match="/">
  <xt:document href="out.xml"><d>d</d></xt:document>
</xsl:template>
</xsl:stylesheet>