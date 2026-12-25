<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a LOCAL document() whose file is missing. libxml2 2.11.9 leaves NO `I/O warning` row for it
       (xmlFileOpen_real answers NULL through xmlCheckFilename without raising), only xsltproc's loader
       fallback `warning: failed to load external entity "..."`; the transform still succeeds with an empty
       node-set (probe2.py / probe3.py). -->
  <xsl:template match="/">
    <out foo="{document('m215b3-missing.xml')}"/>
  </xsl:template>
</xsl:stylesheet>