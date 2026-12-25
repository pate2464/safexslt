<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- shape f: a PARAM redeclaring the principal's earlier VARIABLE -> the
       param is registered LAST and wins (accepted: the redefinition error needs
       inst->doc == def->comp->inst->doc, variables.c:1326-1328). -->
  <xsl:param name="f" select="'F_INC'"/>
</xsl:stylesheet>