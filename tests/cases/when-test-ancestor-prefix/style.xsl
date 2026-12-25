<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- The @test prefix `p` is declared on the TEMPLATE — an ancestor of the
       xsl:when, not on the when itself. libxslt builds the in-scope list at
       the precompute walk (preproc.c:2349 `xmlGetNsList(inst->doc, inst)`)
       and assigns it per eval (transform.c:424), so the ancestor's
       declaration resolves. -->
  <xsl:template match="/" xmlns:p="urn:p">
    <xsl:choose>
      <xsl:when test="//p:mark">yes</xsl:when>
      <xsl:otherwise>no</xsl:otherwise>
    </xsl:choose>
  </xsl:template>
</xsl:stylesheet>