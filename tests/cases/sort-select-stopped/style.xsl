<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a FAILING xsl:sort select is a libxslt EMPTY-STOPPED site. xsltutils.c:1092 `res =
       xmlXPathCompiledEval(comp->comp, ctxt-> xpathCtxt);` and :1135-1137 `else { ctxt->state =
       XSLT_STATE_STOPPED; results[i] = NULL; }` — NO `xsltTransformError`, so libxslt logs NOTHING here and
       the CLI prints only `no result for %s` with rc 10 (xsltproc.c:393-394, :403-405). Before this step our
       engine propagated the raw XPath error as `Runtime` (rc 9) carrying its own text. This is the twin of
       xsl:if / xsl:when's `res == -1` arm, reached through `stop_silent`'s no-log-place note. `$nope` is an
       undeclared variable. Both sides must FAIL; the rc and the empty logged text are locked by
       `a_failing_sort_select_is_an_empty_stopped_site` and
       `a_failing_sort_select_stays_silent_behind_an_earlier_rejection`. -->
  <xsl:template match="/">
    <out>
      <xsl:apply-templates select="root/item">
        <xsl:sort select="$nope"/>
      </xsl:apply-templates>
    </out>
  </xsl:template>
  <xsl:template match="item">
    <r><xsl:value-of select="."/></r>
  </xsl:template>
</xsl:stylesheet>