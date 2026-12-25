<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- (a) — the RUN road's log, on a site that returns `Err`.

     Before this step `apply_stylesheet`'s run arm printed the run's OWN error
     text and never the log, so the variable-lookup hook's two lines were pushed
     into `DocFailures::log` and then DROPPED. Three raisers land here, in order:

     1. the variable-lookup hook. libxslt registers `xsltXPathVariableLookup` on
        the XPath context (variables.h:32); on a miss it raises
        `xsltTransformError(tctxt, NULL, tctxt->inst, "Variable '%s' has not
        been declared.\n", name)` (variables.c:2349-2358). `inst` is NULL, so
        xsltPrintErrorContext falls back to `ctxt->inst` — the
        `xsl:value-of` element the sequence constructor pinned at
        transform.c:2761 — and prints the `runtime error:` context line BEFORE
        the message (xsltutils.c:700-701/780).
     2. libxml2's OWN engine line. The lookup returns NULL, so the op raises
        `XP_ERROR0(XPATH_UNDEF_VARIABLE_ERROR)` (libxml2 2.11.9 xpath.c:13112)
        → `xmlXPathErr` (:705) → the message table's `"Undefined variable\n"`
        (:610) → error.c:413 `xmlFormatError`. It never touches `ctxt->state`.
     3. the site. transform.c:4566-4568 raises
        `xsltTransformError(ctxt, NULL, inst, "XPath evaluation returned no
        result.\n")` and only THEN sets `XSLT_STATE_STOPPED`, so rc is 10
        (xsltproc.c:393-394) and the site's own pair rides in the log too.

     Judge: rc 10, empty stdout, and the five lines below BYTE-MATCH on stderr. -->
<xsl:template match="/"><xsl:value-of select="$nope"/></xsl:template>

</xsl:stylesheet>