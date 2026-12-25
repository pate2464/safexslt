<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the DIRECT-pattern road's pair COUNT.

     `a[1][current(1)]` is a CONSECUTIVE-predicate pattern, so libxslt marks it
     `direct` (pattern.c:454-470) and `xsltTestCompMatchDirect` re-evaluates the
     WHOLE pattern as an absolute XPath (:565). When that evaluation fails it
     returns **-1** (:572-573) — for ANY failure, including a registered
     function's `xsltTransformError` — and `xsltGetTemplate` only stops on
     `== 1` (:2342-2350). The WALK that called it goes on too:
     `xsltApplyTemplates`'s per-node loop (transform.c:5070-5101) has NO state
     check, so TWO `<a>` candidates answer TWO pairs

       runtime error: file … line 3 element template
       current() : function uses no argument
       runtime error: file … line 3 element template
       current() : function uses no argument

     The run still FAILS: `xsltTransformError` raised the state
     (xsltutils.c:770-772) and `xsltApplyStylesheetInternal` nulls the result for
     ANY state != OK (transform.c:6171-6175) — rc 9, empty stdout. That is the
     half of the fix that must land WITH the swallow: without it, rc 9 becomes
     rc 0 WITH OUTPUT and this case would fail. -->
<xsl:template match="a[1][current(1)]"><mark/></xsl:template>

<xsl:template match="/"><xsl:apply-templates/></xsl:template>

</xsl:stylesheet>