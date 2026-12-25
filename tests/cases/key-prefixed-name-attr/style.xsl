<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:p">

  <xsl:key p:name="k" match="item" use="@id"/>

  <xsl:template match="/"><out/></xsl:template>

</xsl:stylesheet>