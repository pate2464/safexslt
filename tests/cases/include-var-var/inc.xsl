<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- redeclares the principal's variable `v` — a REGISTRATION-time error even across the include (the check
       never compares documents). -->
  <xsl:variable name="v" select="'IV'"/>
</xsl:stylesheet>