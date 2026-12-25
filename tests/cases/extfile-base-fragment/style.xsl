<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- xmlBuildURI's step 2 (uri-2.11.9.c:1978-2001) — a reference with NO path, NO server and NO port names the
     CURRENT DOCUMENT, so the BASE's components are the answer and the reference's fragment overrides the
     base's. options.json runs `-o out.xml`, which is ctxt->outputFile (transform.c:3468), so `href="#f"`
     writes "out.xml#f" — NOT "#f". The old string-level merge kept the fragment alone and wrote "#f" beside
     out.xml. -->
  <xsl:template match="/">
    <out><xsl:document href="#f">body</xsl:document></out>
  </xsl:template>
</xsl:stylesheet>