<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- an ERRORING global declared FIRST, a failing-`document()` global SECOND. libxslt's
       xsltEvalGlobalVariables DISCARDS each failure and keeps walking (variables.c:1346-1356), so the second
       global's document() still records its uri even though the first already failed. The oracle reports
       `Cannot resolve URI missing.xml` (raised AHEAD of the transform's own error, xslt.pxi:577-583); our
       engine used to stop at the first Err and report the global's error instead. `missing.xml` does not
       exist, so BOTH sides fail; this case locks that the transform keeps failing (it must never start
       succeeding) and that the later global is still evaluated. The uri itself is unscored — difftest ignores
       stderr when both sides fail — so the discrimination lives in the unit test
       an_erroring_global_first_still_lets_a_later_document_record_its_uri. -->
  <xsl:variable name="b" select="document()"/>
  <xsl:variable name="a" select="document('missing.xml')"/>
  <xsl:template match="/">
    <out/>
  </xsl:template>
</xsl:stylesheet>