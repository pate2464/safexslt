<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the SEQUENCE-CONSTRUCTOR depth guard as a LOG ENTRY.

     transform.c:2358-2368: `xsltTransformError(ctxt, NULL, list, …)` prints
     xsltPrintErrorContext's line FIRST (xsltutils.c:780) with `list` = the
     sequence constructor's FIRST node, then the message (:781), and the site then
     sets `XSLT_STATE_STOPPED` — rc 10 (xsltproc.c:393-394).

     Ours carried the message as `Error::Stopped` and printed it from the CLI's
     unlogged arm, so the `runtime error:` line was MISSING.

     Judge: rc 10, empty stdout, and the three lines below BYTE-MATCH. -->
<xsl:template match="/"><xsl:apply-templates select="/"/></xsl:template>

</xsl:stylesheet>