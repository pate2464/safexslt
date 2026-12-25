<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    xmlns:p="urn:p"
    exclude-result-prefixes="xt p"
    extension-element-prefixes="xt">
<!-- transform.c:3702-3710: the "xhtml" local part of a BOUND prefix LOGS "xsltDocumentElem: unsupported
     method xhtml" and does NOT `goto error`: `ctxt->type = XSLT_OUTPUT_HTML` and `htmlNewDocNoDtD`, so the
     element RUNS and the save takes the XHTML arm. The pair raises the state OK->ERROR only
     (xsltutils.c:770-772), so the walk reaches the next element. The judge answers rc 9, EMPTY stdout and
     files=['d1.xml', 'out.xml']; the old deferral unwound before the later element. rc-parity guard only —
     difftest.py:231 does not compare files on a both-fail case. -->
<xsl:template match="/">
  <out>
    <xt:document href="d1.xml" method="p:xhtml"><d>d</d></xt:document>
    <xt:document href="out.xml"><d>d</d></xt:document>
  </out>
</xsl:template>
</xsl:stylesheet>