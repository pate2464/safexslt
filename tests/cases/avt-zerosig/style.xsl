<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- templates.c:809-830 (xsltAttrListTemplateProcess) — `foo="{}"` compiles to ZERO segments
     (attrvt.c:236-241), so `xsltEvalAVT` never calls xsltEvalXPathStringNs and the state is still OK when the
     site logs. The state is raised OK → XSLT_STATE_ERROR (xsltutils.c:770-772), the result is nulled at the
     END (transform.c:6173) and xsltproc exits 9. -->
<xsl:template match="/">
  <out foo="{}">x</out>
</xsl:template>

</xsl:stylesheet>