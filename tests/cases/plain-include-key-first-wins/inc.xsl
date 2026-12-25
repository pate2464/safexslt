<?xml version="1.0"?>
<!-- The INCLUDED root's `xsl:key`, parsed THROUGH the parent style at the
     xsl:include element's position (imports.c:265 -> xsltParseStylesheetTop),
     so it is the FIRST entry of `style->keys`. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="k" match="i" use="@a"/>
</xsl:stylesheet>