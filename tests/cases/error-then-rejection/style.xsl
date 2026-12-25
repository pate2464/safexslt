<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- an ERRORING global declared FIRST and a uri `xmlParseURI` rejects in a LATER global. libxslt evaluates
       every global and logs each failure (variables.c:1346-1356), so the oracle's `_error_log.last_error`
       names the rejection, not the arity error. Both sides must fail. -->
  <xsl:variable name="g0" select="document()"/>
  <xsl:variable name="g1" select="document('da ta1.xml')"/>
  <xsl:template match="/">
    <out>1</out>
  </xsl:template>
</xsl:stylesheet>