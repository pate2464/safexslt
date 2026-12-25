<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- Transcoding applies to the html path too: the UTF-8 dump is converted to windows-1251 bytes after the
     html dump (probe D1). -->
<xsl:output method="html" encoding="windows-1251"/>
<xsl:template match="@*|node()">
  <xsl:copy>
    <xsl:apply-templates select="@*|node()"/>
  </xsl:copy>
</xsl:template>
</xsl:stylesheet>