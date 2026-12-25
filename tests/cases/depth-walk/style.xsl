<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the DEFAULT-WALK depth guard as a LOG ENTRY, and the one site whose context line names an INPUT node.

     transform.c:1997-2006: `xsltTransformError(ctxt, NULL, cur, …)` passes `cur`,
     a node of the SOURCE tree, so xsltPrintErrorContext reads `cur->doc->URL`
     (xsltutils.c:697) — the INPUT document's URL, not the stylesheet's — and
     names the element the walk stopped ON.

     A template-less stylesheet runs the built-in default rules, so the walk
     descends the input until the depth cap.

     Judge: rc 10, empty stdout, `runtime error: file <input url> line 2 element n4` + the message,
     BYTE-MATCH. -->
<!-- no xsl:template at all: the default rules walk the source tree -->

</xsl:stylesheet>