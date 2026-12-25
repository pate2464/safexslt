<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<xsl:variable name="x" select="'val'"/>

<xsl:template match="/">
  <out a="{$x}" b="pre{$x}post" c="{count(//i)}" d="{@nope}" e="{//nonexistent}">
    <inner n="{name()}" m="{1 + 2}"/>
  </out>
</xsl:template>

</xsl:stylesheet>