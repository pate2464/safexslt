<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- shape a: redeclares the principal's earlier `a` -> this wins (it is the
       LAST registration in document order). -->
  <xsl:param name="a" select="'A_INC'"/>
  <!-- shape c: the principal does NOT declare `c` -> the include's value is the
       only one (a control that must not change). -->
  <xsl:variable name="c" select="'C_INC'"/>
</xsl:stylesheet>