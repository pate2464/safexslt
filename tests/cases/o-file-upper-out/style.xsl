<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- xmlFileOpenW matches its two prefixes with xmlStrncasecmp (2.11.9 xmlIO.c:894/:900), so an UPPER-CASE
     `file:///` is the same form. options.json runs `-o "FILE:///OUT.XML"` and the file that lands is
     "OUT.XML" in the case directory. The 2.16.0 translation also matched case-insensitively, but kept the
     leading slash — the drive root. -->
  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
</xsl:stylesheet>