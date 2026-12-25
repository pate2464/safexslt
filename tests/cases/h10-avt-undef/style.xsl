<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common"
                extension-element-prefixes="exsl">

<!-- `<exsl:document href="{$v}.xml">` with `v` undeclared. The href is a
     runtime-AVT, so `xsltEvalAVT` runs it through `xmlXPathEvalExpression` and
     libxslt's registered lookup misses:

     1. the variable-lookup hook raises
        `xsltTransformError(tctxt, NULL, tctxt->inst, "Variable '%s' has not been
        declared.\n", "v")` (variables.c:2349-2358). `inst` is NULL, so
        xsltPrintErrorContext falls back to `ctxt->inst` — the `exsl:document`
        element the sequence constructor pinned (transform.c:2761) — and prints
        the `runtime error:` context line BEFORE the message (xsltutils.c:700-
        701/780).
     2. libxml2's OWN engine line. The lookup returns NULL, so the op raises
        `XP_ERROR0(XPATH_UNDEF_VARIABLE_ERROR)` (libxml2 2.11.9 xpath.c:13112)
        → `xmlXPathErr` (:705) → the message table's `"Undefined variable\n"`
        (:610) → error.c:413 `xmlFormatError`. It never touches `ctxt->state`.

     There is NO site-level pair: the AVT road's own message is not reached, and
     the state is STOPPED (templates.c:166) → rc 10 (xsltproc.c:393-394), so the
     run fails and nothing is written. The three lines below are ALL of them.

     Judge: rc 10, empty stdout, and the three lines below BYTE-MATCH on stderr. -->
<xsl:template match="/">
  <exsl:document href="{$v}.xml"><out>ok</out></exsl:document>
</xsl:template>

</xsl:stylesheet>