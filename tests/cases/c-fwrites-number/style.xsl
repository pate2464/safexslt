<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
 xmlns:func="http://exslt.org/functions" extension-element-prefixes="func">

<!-- (b) — the SWALLOW side of libexslt's "cannot write to result tree while executing a function".

     A `func:function` body that writes result nodes lands on the `fake` node, so
     libexslt functions.c:474-480 answers through `xsltGenericError`
     (xsltutils.c:575-583 — a plain `vfprintf` on `xsltGenericErrorContext`):
     NO `runtime error:` context line and NO `ctxt->state` change. `goto error`
     (:481) then SKIPS the `valuePush` (:479), so libxml2's FUNC op trips
     `ctxt->valueNr != frame + 1` → `XPATH_STACK_ERROR` (2.11.9 xpath.c:13197-
     13199) and prints `XPath error : Stack usage error`. `xmlXPathEvalExpression`
     therefore answers NULL.

     `xsl:number` SWALLOWS that NULL: numbers.c:746/808 leave amount 0 and insert
     NOTHING, and the run goes ON with state OK. Ours raised
     `EvalError::TransformError` instead, and `number_get_value` PROPAGATES a
     `TransformError` — so the run FAILED and the output was empty where the judge
     renders `<n></n>` with rc 0. The variant is now `EvalError::StackError`,
     which `number_get_value` swallows like every other engine error.

     Judge: rc 0, `<n></n>`, and the TWO bare lines on stderr. -->
<func:function name="func:w"><xsl:element name="elem"/><func:result select="'r'"/></func:function>

<xsl:template match="/"><n><xsl:number value="func:w()"/></n></xsl:template>

</xsl:stylesheet>