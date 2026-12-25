<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
 xmlns:func="http://exslt.org/functions" extension-element-prefixes="func">

<!-- (b) — the `data->error` arm's SWALLOW side.

     A `func:result` with a @select AND non-empty content is an error: libexslt
     functions.c:738-744 answers through `xsltGenericError`
     (xsltutils.c:575-583 — a plain `vfprintf` on `xsltGenericErrorContext`), so
     the line is BARE (NO `runtime error:` context line, NO `ctxt->state` change),
     and THEN sets `data->error = 1` and returns WITHOUT storing a result.

     The call's :455-456 `if (data->error != 0) goto error;` SKIPS the
     `valuePush` (:479), so libxml2's FUNC op trips `ctxt->valueNr != frame + 1`
     → `XPATH_STACK_ERROR` (2.11.9 xpath.c:13197-13199) and prints
     `XPath error : Stack usage error`. `xmlXPathEvalExpression` answers NULL.

     `xsl:number` SWALLOWS that NULL: numbers.c:746/808 leave amount 0 and insert
     NOTHING, and the run goes ON with state OK. Ours raised
     `EvalError::TransformError` instead, and `number_get_value` PROPAGATES a
     `TransformError` — so the run FAILED (rc 9, empty stdout) where the judge
     renders `<n></n>` with rc 0. The variant is now `EvalError::StackError`, and
     the TWO bare lines are logged at their own sites.

     Judge: rc 0, `<n></n>`, and the two bare lines on stderr. -->
<func:function name="func:sc"><func:result select="'1'">c</func:result></func:function>

<xsl:template match="/"><n><xsl:number value="func:sc()"/></n></xsl:template>

</xsl:stylesheet>