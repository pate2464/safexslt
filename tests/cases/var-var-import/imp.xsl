<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- guard: redeclares `v` in the IMPORT's own style — accepted (different document), and the principal's
       value wins. -->
  <xsl:variable name="v" select="'IMP'"/>
</xsl:stylesheet>