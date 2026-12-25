<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="xml" indent="no"/>

  <!-- an INCLUDED xsl:variable redeclaring the principal's xsl:variable. The oracle REJECTS at stylesheet
       PARSE time: libxslt parses the included root THROUGH the parent style (imports.c:265), so both
       declarations register in the parent's style->variables, and xsltRegisterGlobalVariable's redefinition
       check (variables.c:1405-1416) walks the WHOLE list and NEVER compares documents -> "redefinition of
       global variable v" -> style->errors++ -> the load fails (xslt.c:6715, XSLTParseError). The check flags
       only variable+variable (:1407-1408) — a param beside a variable is legal (case include-dup-global).
       Both sides fail here; the error text is not compared. -->

  <xsl:variable name="v" select="'PV'"/>
  <xsl:include href="inc.xsl"/>

  <xsl:template match="/">
    <out><xsl:value-of select="$v"/></out>
  </xsl:template>
</xsl:stylesheet>