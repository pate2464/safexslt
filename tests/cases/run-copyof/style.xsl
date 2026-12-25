<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- (a) — a site that logs NOTHING of its own, on the RUN road.

     transform.c:4503-4506 (`xsltCopyOf`'s `res == NULL`) sets
     `ctxt->state = XSLT_STATE_STOPPED` and says NOTHING — the state decides rc
     10 (xsltproc.c:393-394) and no pair is logged at the site. What the judge
     prints is therefore ONLY the variable-lookup hook's two lines (raised
     DURING the evaluation, variables.c:2349-2358 + libxml2 2.11.9 xpath.c:
     13112 → :610), under the context line of the `xsl:copy-of` element that
     `ctxt->inst` names.

     Ours used to print `XPath evaluation failed: TransformError(…)` — our OWN wrapper, which libxslt never
     writes.

     Judge: rc 10, empty stdout, and the three lines below BYTE-MATCH on stderr. -->
<xsl:template match="/"><xsl:copy-of select="$nope"/></xsl:template>

</xsl:stylesheet>