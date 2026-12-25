<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common">

<!-- registered the common module's `document` ELEMENT on the SAME ExtElement::Document as xsl:document
     (libexslt/common.c:120-123 uses libxslt's xsltDocumentComp/xsltDocumentElem). Probe what it does. -->

<xsl:template match="/">
  <out>
    <d1><exsl:document href="../../../target/m31b-exsl-doc-1.xml"><a>ONE</a></exsl:document></d1>
    <d2><exsl:document><b>TWO</b></exsl:document></d2>
    <d3><xsl:value-of select="count(/exsl:document)"/></d3>
  </out>
</xsl:template>

</xsl:stylesheet>