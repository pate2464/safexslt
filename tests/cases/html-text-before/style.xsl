<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- a NON-BLANK text node before the html root breaks the walk (transform.c:6108-6109) → the XML branch keeps
     the declaration. Probe P2. -->
<xsl:template match="/">
  <xsl:text>hello</xsl:text><html/>
</xsl:template>
</xsl:stylesheet>