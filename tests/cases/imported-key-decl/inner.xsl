<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:key name="k" match="*" use="my:txt" xmlns:my="urn:my"/>

  <xsl:template match="*">
    <v><xsl:value-of select="count(key('k', 'T'))"/></v>
  </xsl:template>

</xsl:stylesheet>