<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- templates.c:805-830 (xsltAttrListTemplateProcess) — xsltEvalAVT returns NULL
     when a segment's expression fails, which sets XSLT_STATE_STOPPED inside
     xsltEvalXPathStringNs (templates.c:166); the C then logs libxslt's own
     "Internal error: Failed to evaluate the AVT of attribute 'foo'." and
     `goto error`. The state nulls the result (transform.c:6173), so the output is
     empty and xsltproc exits 10 — not the rc 9 / our own text we used to report. -->
<xsl:template match="/">
  <out foo="{$nope}">x</out>
</xsl:template>

</xsl:stylesheet>