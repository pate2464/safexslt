<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- xsltproc.c:626-627 matches the SHORT spelling of the nonet flag as well as the long one, so the
       single-dash form runs the same refusal. Before this task our scan listed only the long spelling and
       answered "Unknown option" plus rc 3 where the judge ran. -->
  <xsl:template match="/">
    <out foo="{document('http://example.invalid/m215b3b.xml')}"/>
  </xsl:template>
</xsl:stylesheet>