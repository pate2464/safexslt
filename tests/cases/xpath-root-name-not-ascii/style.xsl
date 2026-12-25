<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><r><xsl:copy-of select="/é/é"/><xsl:copy-of select="/é|/é/c"/><xsl:value-of select="count(//é/b)"/></r></xsl:template>
</xsl:stylesheet>
