<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- when SEVERAL document() loads fail, the transform SUCCEEDS. libxslt pushes an EMPTY node-set per
       failure and logs nothing (xsltDocumentFunctionLoadDocument -> goto out_fragment, functions.c: 121-145),
       so there is no uri to report and the result is written. Both files below are MISSING, so this case
       locks that our transform now succeeds with <r/>. The EMPTY-node-set semantics (not(), boolean(),
       count()) are locked by the unit tests, because the oracle's stand-in is one document node and would
       disagree. -->
  <xsl:template match="/">
    <r>
      <xsl:copy-of select="document('nope1.xml')"/>
      <xsl:copy-of select="document('nope2.xml')"/>
    </r>
  </xsl:template>
</xsl:stylesheet>