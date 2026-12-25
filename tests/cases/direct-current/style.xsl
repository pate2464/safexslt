<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the DIRECT-pattern road's `current()` arity line.

     `a[1][current(1)]` is a CONSECUTIVE-predicate pattern, so libxslt marks it
     `direct` (pattern.c:454-470) and `xsltTestCompMatchDirect` re-evaluates the
     WHOLE pattern as an absolute XPath (:565). `current(1)` reaches
     `xsltCurrentFunction` (functions.c:1058-1075), which raises
     `xsltTransformError(tctxt, NULL, NULL, "current() : function uses no
     argument\n")` + `XPATH_INVALID_ARITY`.

     `node` is NULL, so xsltPrintErrorContext falls back to `ctxt->inst`
     (xsltutils.c:700-701) — and `xsltTestCompMatch` pinned `inst` to
     `comp->node`, the `xsl:template` the pattern was compiled from
     (pattern.c:977-979, restored at :1101). The judge therefore answers

       runtime error: file … line <the template's own line> element template
       current() : function uses no argument

     and NOT the `xsl:apply-templates` the walk is inside. Ours printed the RAW `TransformError("current() :
     function uses no argument")` with no context line and no log, because matcher.rs's `WalkCurrentFn`
     duplicates the arity check WITHOUT the transform context. The line now travels through `PatternErrorSink`
     with `comp->node` as the context element.

     ONE candidate → the judge and we answer BYTE FOR BYTE on (stdout, rc, stderr). -->
<xsl:template match="a[1][current(1)]"><mark/></xsl:template>

<xsl:template match="/"><xsl:apply-templates/></xsl:template>

</xsl:stylesheet>