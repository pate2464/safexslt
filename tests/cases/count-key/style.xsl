<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the same continuation on the OTHER registered-function road.

     `key('k')` with one argument raises libxslt's OWN `xsltTransformError(tctxt, NULL, NULL, "key() : expects
     two arguments\n")` (functions.c:374-379) through `TransformContext::fn_error`, NOT through the matcher's
     `PatternErrorSink`. Inside a CONSECUTIVE-predicate pattern the direct re-evaluation swallows it as -1
     (pattern.c:572-576) exactly like `current()`, so the walk goes ON and TWO candidates answer TWO pairs at
     rc 9 with empty stdout.

     This is the shape that proves the STATE carries the failure: `fn_error`
     returns an `EvalError` the matcher now discards, and the run fails only
     because `xsltApplyStylesheetInternal` nulls the result for any state != OK
     (transform.c:6171-6175). -->
<xsl:template match="a[1][key('k')]"><mark/></xsl:template>

<xsl:template match="/"><xsl:apply-templates/></xsl:template>

</xsl:stylesheet>