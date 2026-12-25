<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" >
  <xsl:key name="k" match="page" use="string(document('data.xml'))"/>
  <xsl:template match="page"/>
</xsl:stylesheet>
