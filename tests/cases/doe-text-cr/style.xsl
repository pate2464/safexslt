<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- Probe P18: the raw write is xmlOutputBufferWriteString — a CR inside DOE
     text passes through as a literal CR, NOT &#13; (escaped text would give
     a&#13;b). -->
<xsl:template match="/">
  <out><xsl:text disable-output-escaping="yes">a&#13;b</xsl:text></out>
</xsl:template>

</xsl:stylesheet>