<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <!-- pred genid -->
  <xsl:key name="k" match="i" use="@n"/>

  <xsl:template match="i[generate-id(.)=generate-id(key('k','1')[1])]">PRED</xsl:template>

</xsl:stylesheet>