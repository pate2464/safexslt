<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- shape b: `b` — the principal declares it AFTER this include, so the
       principal's registration is LAST and wins. -->
  <xsl:param name="b" select="'B_INC'"/>
  <!-- shape d: the principal does NOT declare `d` -> D_INC (a control). -->
  <xsl:param name="d" select="'D_INC'"/>
  <!-- shape e: `e` declared here BEFORE the nested include, which declares it
       too -> the nested file's registration is LAST -> E_INC2 wins. -->
  <xsl:param name="e" select="'E_INC1'"/>
  <xsl:include href="inc3.xsl"/>
</xsl:stylesheet>