<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the FIRST prefix of xmlFileOpenW (2.11.9 xmlIO.c:894-899) is "file://localhost/" — 17 bytes, matched with
     xmlStrncasecmp, and on _WIN32 the remainder starts at :896. options.json runs `-o
     "file://localhost/out.xml"`, so the file that lands is "out.xml" in the case directory. The old 2.16.0
     translation sliced from byte 16 and kept the slash ("/out.xml"), which is the drive root and cannot be
     written. -->
  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
</xsl:stylesheet>