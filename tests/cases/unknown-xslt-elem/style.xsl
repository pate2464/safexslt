<?xml version="1.0"?>
<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">

<!-- diagnosis: an element in the XSLT namespace whose name is NOT an instruction. IS_XSLT_ELEM_FAST
     (xslt.c:4573) matches by NAMESPACE only, then xsltGetXSLTElementTypeByNode finds no name →
     xsltParseUnknownXSLTElem (xslt.c:4343) logs "Unknown XSLT element 'r'" to stderr and DROPS the element
     from the output (rc stays 0). The template's default xmlns makes <r> an XSLT-namespace element. -->
<xsl:template xmlns="http://www.w3.org/1999/XSL/Transform" match="/">
  <r>STATIC</r>
</xsl:template>

</xsl:stylesheet>