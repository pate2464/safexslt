<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" >
  <xsl:variable name="g"><xsl:copy-of select="document('data.xml')"/></xsl:variable>
  <xsl:template match="page"/>
</xsl:stylesheet>
