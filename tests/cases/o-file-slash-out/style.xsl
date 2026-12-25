<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the CLI's `-o` is an OUTPUT open, so its name goes through xmlFileOpenW (2.11.9 xmlIO.c:884-922), NOT
     2.16.0's xmlConvertUriToPath. options.json runs `-o "file:///out.xml"`; on _WIN32 the remainder starts
     AFTER the whole 8-byte prefix (:900-902), so the file that lands is "out.xml" in the case directory. -->
  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
</xsl:stylesheet>