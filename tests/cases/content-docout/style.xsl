<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:func="http://exslt.org/functions"
                extension-element-prefixes="func">

  <!-- verification, the sharpest form of the divergence. Inside an xsl:document libxslt swaps ctxt->output to
       the NEW document's doc (transform.c:3743, restored at :3851), so a func:result taking the CONTENT
       branch there (functions.c:789-793 swaps only insert) creates its fragment's nodes owned by the DOCUMENT
       being written rather than by the main result tree. Everything ctxt->output is read for is that
       ownership (templates.c:232, transform.c:928/1050/4036/4120/4122 and the copy->doc fixups at
       :1346/:1683/:2488), so the only observable would be a freed-tree crash — which xsltproc cannot show.
       This case pins the two files' bytes: the written document and the main result. -->

  <func:function name="func:frag">
    <func:result>D<xsl:text>|</xsl:text><e a="1">E</e><xsl:copy-of select="/doc/i"/></func:result>
  </func:function>

  <xsl:template match="/">
    <r>
      <!-- inside the document: ctxt->output is the document's doc -->
      <xsl:document href="../../../target/m34a2f-docout.xml">
        <doc><xsl:value-of select="func:frag()"/><xsl:copy-of select="func:frag()"/></doc>
      </xsl:document>
      <!-- back on the main result tree afterwards -->
      <a><xsl:value-of select="func:frag()"/></a>
      <b><xsl:copy-of select="func:frag()"/></b>
    </r>
  </xsl:template>

</xsl:stylesheet>