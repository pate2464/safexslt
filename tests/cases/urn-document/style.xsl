<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- an `xml:base` WITH A SCHEME. tree.c:5053-5056 stops the xml:base walk at an http://, ftp:// or urn:
       base, so `urn:x` reaches document() as the base. xmlBuildURI (uri.c:1903) inherits the base's scheme
       (uri.c:2020-2022) and xmlSaveUri (uri.c:1744) writes scheme + ":" + path, so `data.xml` resolves to
       `urn:data.xml`, which cannot be loaded. We used to drop the scheme and load the local data.xml (printed
       TOP), so the two sides still disagreed: empty vs "TOP". -->
  <xsl:template match="/">
    <r xml:base="urn:x">
      <xsl:value-of select="string(document('data.xml'))"/>
    </r>
  </xsl:template>
</xsl:stylesheet>