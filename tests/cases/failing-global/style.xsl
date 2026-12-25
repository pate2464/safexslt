<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a FAILING global is XSLT_STATE_STOPPED, not ERROR. libxslt logs `Evaluating global variable g failed`
       through xsltTransformError (which sets state=ERROR, xsltutils.c:770-772) and THEN sets `ctxt->state =
       XSLT_STATE_STOPPED` (variables.c:1166-1173). The walk over the remaining globals CONTINUES
       (variables.c:1346-1354 ignores the return value), `xsltApplyStylesheetInternal` nulls the result at the
       END (transform.c:6173), and xsltproc exits 10 after `no result for %s` (xsltproc.c:393-394, :403-405) —
       not 9 (:391-392), which is what the ERROR-only mapping gave before. `select="$nope"` is the failure:
       libxml2 reports `Variable 'nope' has not been declared` (variables.c:2349-2358) and
       `xmlXPathCompiledEval` returns NULL. -->
  <xsl:variable name="g" select="$nope"/>
  <xsl:template match="/">
    <out/>
  </xsl:template>
</xsl:stylesheet>