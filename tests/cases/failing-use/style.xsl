<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:key name="k" match="i" use="nope()"/>

  <xsl:template match="/">
    <v><xsl:value-of select="count(key('k','x'))"/></v>
  </xsl:template>

</xsl:stylesheet>