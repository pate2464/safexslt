<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the EMPTY-host authority. The "%2F%2F" in the host decodes to "//", so xmlSaveUri re-emits the server
     "//h" VERBATIM (uri-2.11.9.c:1166-1176) and the computed name is "////h/p". Its parse carries an EMPTY
     host (server NULL, :495-500) and the path "//h/p", whose mkdir of the UNC "//h" fails → ret < 0 → the
     SILENT SKIP at transform.c:3491 → rc 0 and NO file on BOTH sides. -->
  <xsl:template match="/">
    <out><xsl:document href="//%2F%2Fh/p">b</xsl:document></out>
  </xsl:template>
</xsl:stylesheet>