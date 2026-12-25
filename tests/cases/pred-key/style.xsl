<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <!-- key() inside a match PREDICATE resolves through the transform's function table. -->
  <xsl:key name="k" match="i" use="@n"/>

  <xsl:template match="i[key('k','1')]">PRED</xsl:template>

</xsl:stylesheet>