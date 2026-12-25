<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- xmlFileOpenW has NO `file:/` arm (2.11.9 xmlIO.c:894-907 — only "file://localhost/" and "file:///"), so
     the name reaches _wfopen VERBATIM and the open fails. That matters on Windows, where xsltproc.c:575
     canonicalises `-o C:\out.xml` into exactly `file:/C:/out.xml`: BOTH sides fail while the old 2.16.0
     translation dropped the scheme and the slash and WROTE C:\out.xml. options.json runs the same one-slash
     shape directly. -->
  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
</xsl:stylesheet>