<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- xmlBuildURI PARSES the base as a URI reference (uri-2.11.9.c:1945-1951); one that does not parse — a
       literal space here — is IGNORED, so the reference resolves as-is and document('data.xml') loads the
       LOCAL file. The oracle agrees. The bad base is still echoed as an attribute; only the resolution drops
       it. -->
  <xsl:template match="/">
    <r xml:base="http://x/a b/">
      <xsl:value-of select="string(document('data.xml'))"/>
    </r>
  </xsl:template>
</xsl:stylesheet>