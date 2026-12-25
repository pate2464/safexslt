<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- templates.c:809-830 (xsltAttrListTemplateProcess) — `foo="{$nope}"` compiles to ONE segment,
     `xsltEvalXPathStringNs` runs and `xmlXPathCompiledEval` answers NULL, so templates.c:166 sets
     XSLT_STATE_STOPPED *inside* the eval and `xsltTransformError` does NOT overwrite it (xsltutils.c:770-772)
     → rc 10. The C raises the site through `xsltTransformError(ctxt, NULL, attr->parent, …)` — the SAME call
     the ZERO-SEGMENT road (`foo="{}"`) uses — so xsltPrintErrorContext prints `runtime error: file <url> line
     <n> element <name>` from the element OWNING the attribute BEFORE libxslt's own `Internal error: Failed to
     evaluate the AVT of attribute 'foo'.` (xsltutils.c:697/715-727/780). -->
<xsl:template match="/">
  <out foo="{$nope}">x</out>
</xsl:template>

</xsl:stylesheet>