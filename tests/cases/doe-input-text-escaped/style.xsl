<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- Probe P12/P24: parsed INPUT text never carries the marker — the default
     rules copy it escaped (transform.c:1937 → xsltCopyText reads the source
     node's name, which is xmlStringText for parsed text). -->
<xsl:template match="/">
  <out><xsl:apply-templates select="r"/></out>
</xsl:template>

</xsl:stylesheet>