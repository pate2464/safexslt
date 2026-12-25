<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- Probe P6b/P9b: marked and plain adjacent text NEVER merge (transform.c:
     1057-1064 merges only on matching markers) — each keeps its own escaping. -->
<xsl:template match="/">
  <out><xsl:text disable-output-escaping="yes">&lt;</xsl:text>a&amp;b<xsl:text>&gt;</xsl:text></out>
</xsl:template>

</xsl:stylesheet>