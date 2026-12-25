<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="xml" indent="no"/>

  <!-- a global xsl:variable followed by an xsl:param with the SAME name, ONE document. The oracle REJECTS at
       apply time: xsltEvalGlobalVariables fills ctxt->globalVars from the head of the REVERSE-document-order
       registration list (xsltRegisterGlobalVariable PREPENDS, variables.c: 1419-1420), so the PARAM lands in
       the hash first and the VARIABLE is walked as a same-document duplicate -> "Global variable v already
       defined" (variables.c:1320-1334) -> XSLT_STATE_ERROR (xsltutils.c:770) -> the run fails
       (transform.c:6173). The mirror (param-then-variable, xalan/variableerr11) is ACCEPTED and prints the
       variable — the flag needs the LATER-walked declaration to be the variable. Both sides fail here; the
       error text is not compared. -->

  <xsl:variable name="v" select="'ABC'"/>
  <xsl:param name="v" select="'XYZ'"/>

  <xsl:template match="/">
    <out><xsl:value-of select="$v"/></out>
  </xsl:template>
</xsl:stylesheet>