<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- an http:// base keeps its AUTHORITY. `normalize_path` collapsed the authority's "//" (`http://x/` +
       `data.xml` used to give `http:/x/data.xml`); xmlSaveUri (uri.c:1744-1762) writes scheme ":" "//"
       authority path, so the oracle builds `http://x/data.xml`. The case pins the RESOLUTION: dropping the
       authority would have loaded a local data.xml instead. -->
  <xsl:template match="/">
    <r xml:base="http://x/">
      <xsl:value-of select="string(document('data.xml'))"/>
    </r>
  </xsl:template>
</xsl:stylesheet>