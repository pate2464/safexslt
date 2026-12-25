<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- variables.c:1166-1173 (xsltEvalGlobalVariable) — a global whose `select` evaluates to NULL logs
     `Evaluating global variable %s failed` through `xsltTransformError(ctxt, NULL, comp->inst, …)` and only
     THEN sets XSLT_STATE_STOPPED (:1173), so the run exits 10 (xsltproc.c:393-394). The node is the DECLARING
     `<xsl:variable>` element ITSELF — NOT a NULL `inst`, which would fall back to `ctxt->inst`
     (xsltutils.c:700-701) — so xsltPrintErrorContext prints that element's `runtime error:` context line
     (:715-727/780). -->
<xsl:variable name="ok" select="1"/>
<xsl:variable name="g" select="$nope"/>
<xsl:template match="/"><out>{$g}</out></xsl:template>

</xsl:stylesheet>