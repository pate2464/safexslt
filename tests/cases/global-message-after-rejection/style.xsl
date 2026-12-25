<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a uri `xmlParseURI` rejects in a GLOBAL is only LOGGED (xsltutils.c:770-772) and the walk CONTINUES, so
       a LATER global whose RTF body emits an `xsl:message` is the LAST entry in the oracle's error log —
       `xsltMessage` writes the content through the SAME handler (xsltutils.c:501-504, 522). Both sides must
       fail. -->
  <xsl:variable name="g0" select="document('da ta1.xml')"/>
  <xsl:variable name="g1"><xsl:message>MSGTEXT</xsl:message></xsl:variable>
  <xsl:template match="/">
    <out>1</out>
  </xsl:template>
</xsl:stylesheet>