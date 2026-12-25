<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a local variable whose select FAILS to evaluate is a libxslt STOPPED site. variables.c:924-929 logs
       `Failed to evaluate the expression of variable '%s'.` through xsltTransformError (which sets
       state=ERROR, xsltutils.c:770-772) and THEN sets `ctxt->state = XSLT_STATE_STOPPED`, so the result is
       nulled at the END (transform.c:6173) and xsltproc exits 10 after `no result for %s`
       (xsltproc.c:393-394, :403-405) — not 9, which is what the ERROR-only mapping gave before.

       `select="$nope"` is the failure: libxml2 reports `Variable 'nope' has not been declared` and
       `xmlXPathCompiledEval` returns NULL, exactly as for the failing global in failing-global — but a LOCAL
       variable's site is variables.c:929, reached from the sequence constructor rather than from
       `xsltEvalGlobalVariables`, so it is a separate code path in libxslt and a separate lock here. -->
  <xsl:template match="/">
    <out>
      <xsl:variable name="v" select="$nope"/>
      <xsl:value-of select="$v"/>
    </out>
  </xsl:template>
</xsl:stylesheet>