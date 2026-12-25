<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- the WIPE. xsltproc.c:759-762 ASSIGN the parse-option set for NOVALID, which DROPS the NONET bit the
       loop set at :628, so the refusal row must NOT print and the plain HTTP row stands instead. -->
  <xsl:template match="/">
    <out foo="{document('http://example.invalid/m215b3b.xml')}"/>
  </xsl:template>
</xsl:stylesheet>