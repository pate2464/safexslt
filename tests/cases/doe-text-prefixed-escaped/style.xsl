<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- Probe P3 — the asymmetry: xsl:text reads DOE with xmlGetNsProp(cur, ...,
     NULL) (xslt.c:4945-4947), which matches BINDING-LESS attributes only, so
     a prefixed xsl:disable-output-escaping does NOT match and stays escaped. -->
<xsl:template match="/">
  <out><xsl:text xsl:disable-output-escaping="yes">&lt;</xsl:text></out>
</xsl:template>

</xsl:stylesheet>