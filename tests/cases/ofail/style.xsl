<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:p="urn:p">
  <!-- A PREFIXED method whose local part is unknown: xslt.c:1236-1250 keeps
       method="foo" + methodURI="urn:p", so transform.c:5978-5982 fails the run
       through xsltTransformError(ctxt, ...) -> XSLT_STATE_ERROR. With the -o
       target the C routes through xsltRunStylesheetUser, whose -1 OUTRANKS the
       state (xsltproc.c:463-464) -> errorno = 11, plus libxslt's own
       `error: file input.xml` + `xsltRunStylesheet : run failed` pair and NO
       `no result for` (that print belongs to the output==NULL branch, :403-405). -->
  <xsl:output method="p:foo"/>
  <xsl:template match="/">
    <out>ok</out>
  </xsl:template>
</xsl:stylesheet>