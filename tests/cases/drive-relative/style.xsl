<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a Windows drive-letter reference is a URI SCHEME in the oracle's libxml2 2.11.9 — xmlParse3986Scheme
       (uri-2.11.9.c:214) has no drive-letter exemption, so xmlBuildURI returns the reference VERBATIM
       (:1932-1938) and the loader opens it as a Windows path. libxml2 2.16's LIBXML_WINPATH_ENABLED
       (uri.c:232 / :1843 / :2027) is NOT ported: it does not exist in the oracle's version, and where it
       fires an absolute reference resolves to itself anyway.

       `C:./data.xml` and `C:sub/data.xml` are drive-RELATIVE: Windows resolves
       them against the current directory of the CWD's drive, i.e. this case
       directory. The `xml:base="http://x/"` is the discriminating part — a
       merge against that base would give `http://x/C:./data.xml` and fail. -->
  <xsl:template match="/">
    <r xml:base="http://x/">
      <xsl:value-of select="string(document('C:./data.xml'))"/>
      <xsl:value-of select="string(document('C:sub/data.xml'))"/>
    </r>
  </xsl:template>
</xsl:stylesheet>