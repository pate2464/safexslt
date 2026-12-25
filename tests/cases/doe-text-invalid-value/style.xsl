<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- Probe P4: the DOE value is warning-only (xslt.c:4955-4960,
     style->warnings++) — "maybe" is accepted and the text stays escaped. -->
<xsl:template match="/">
  <out><xsl:text disable-output-escaping="maybe">&lt;</xsl:text></out>
</xsl:template>

</xsl:stylesheet>