<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a FAILING xsl:if test is a libxslt STOPPED site that logs NOTHING. transform.c:5342-5345 (XSLT_FAST_IF,
       DEFINED at xsltInternals.h:73): `res == -1` -> `ctxt->state = XSLT_STATE_STOPPED; goto error;` with no
       xsltTransformError (the `error:` label just returns; the #else arms at :5381/:5385 are dead code). The
       result is nulled at the END (transform.c:6173), so xsltproc exits 10 after `no result for %s`
       (xsltproc.c:393-394, :403-405) - not 9, which the ERROR-only mapping gave before. `test="$nope"` is
       the failure: libxml2 reports `Variable 'nope' has not been declared` (variables.c:2349-2358) and the
       compiled eval returns NULL. -->
  <xsl:template match="/">
    <out>
      <xsl:if test="$nope">Y</xsl:if>
    </out>
  </xsl:template>
</xsl:stylesheet>