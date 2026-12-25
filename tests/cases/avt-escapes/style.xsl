<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<xsl:variable name="x" select="'val'"/>

<xsl:template match="/">
  <out a="{{$x}}" b="{{{$x}}}" c="{{$x" d="$x}}" e="{{plain}}"/>
</xsl:template>

</xsl:stylesheet>