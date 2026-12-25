<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common"
                extension-element-prefixes="exsl">

<!-- the ZERO-SEGMENT AVT site does NOT stop the walk. `foo="{}"` compiles to zero segments
     (attrvt.c:236-241), so no expression ran and the state was still OK when templates.c:812-822 logged:
     `xsltTransformError` raises OK -> XSLT_STATE_ERROR (xsltutils.c:770-772), rc 9. `goto error`
     (templates.c:826) only RETURNS and BOTH callers ignore the NULL (transform.c:2576 / :2975), and
     CHECK_STOPPED fires only for STOPPED (xsltInternals.h:1811), so the LATER `exsl:document` still runs and
     writes `o1.xml` = `<?xml version="1.0"?>\nhi\n` while the main result is nulled at transform.c:6171-6174.

     VACUOUS on the score run: BOTH sides fail, and difftest.py:231 passes on
     `(not o_ok and not s_ok)` and compares files only when both succeed. The
     end-to-end witness is the CLI unit test
     `a_zero_segment_avt_still_lets_a_later_exsl_document_write`. -->

<xsl:template match="/">
  <out foo="{}"/><exsl:document href="o1.xml">hi</exsl:document>
</xsl:template>

</xsl:stylesheet>