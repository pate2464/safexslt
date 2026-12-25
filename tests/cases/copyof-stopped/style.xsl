<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- transform.c:4503-4506 — xsltCopyOf's `res == NULL` (the select's evaluation FAILED) is `ctxt->state =
     XSLT_STATE_STOPPED;` with NO xsltTransformError. An undeclared variable makes xsltPreCompEval return
     NULL, so the transform stops here and transform.c:6173 nulls the result: nothing is written and xsltproc
     exits 10. -->
<xsl:template match="/">
  <out><xsl:copy-of select="$nope"/></out>
</xsl:template>

</xsl:stylesheet>