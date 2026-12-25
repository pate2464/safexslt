<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="xml" indent="no"/>

  <!-- an include-SPANNING duplicate global. libxslt parses an `xsl:include`d root THROUGH the parent style
       (imports.c:265 -> xsltParseStylesheetTop), so the include's `xsl:param`/`xsl:variable` registers in the
       PARENT's `style->variables` at the include element's DOCUMENT-ORDER position.
       `xsltRegisterGlobalVariable` PREPENDS (variables.c:1419-1420), so that list is REVERSE document order
       and `xsltEvalGlobalVariables` (variables.c:1299-1336) fills `ctxt->globalVars` from the head: the LAST
       declaration of a (`name`, `ns_uri`) IN DOCUMENT ORDER wins — whichever document it came from.

       Only ACCEPTED shapes live here: a variable+variable pair is a REGISTRATION-time error even across an
       include (variables.c:1405-1416 walks the whole list and never compares documents), so the oracle
       REJECTS it and it stays out of this single-stylesheet case. Each shape uses a DISTINCT name so the
       shapes do not interact. -->

  <!-- shape a: the principal declares `a` BEFORE the include and the include
       declares it too -> the include's registration is LAST -> A_INC wins. -->
  <xsl:param name="a" select="'A_PRIN_BEFORE'"/>
  <xsl:include href="inc1.xsl"/>

  <!-- shape b: the principal declares `b` AFTER the include (inc2 declares it)
       -> the principal's registration is LAST -> B_PRIN_AFTER wins. This is the
       direction that agreed by accident before the fix; it must keep agreeing. -->
  <xsl:include href="inc2.xsl"/>
  <xsl:param name="b" select="'B_PRIN_AFTER'"/>

  <!-- shape trip: three declarations in document order T1 / TRIP_INC / T2 ->
       the LAST (T2) wins. A two-way shape cannot tell "include wins" from
       "principal wins". -->
  <xsl:param name="trip" select="'T1'"/>
  <xsl:include href="inc4.xsl"/>
  <xsl:param name="trip" select="'T2'"/>

  <!-- shape f: the principal's VARIABLE comes BEFORE the include's PARAM -> the
       param is registered LAST and lands in the hash first, so the variable is
       never flagged ("already defined" needs inst->doc == def->comp->inst->doc,
       variables.c:1326-1328, and the documents differ) -> F_INC wins. -->
  <xsl:variable name="f" select="'F_PRIN'"/>
  <xsl:include href="inc5.xsl"/>

  <!-- shape g: the mirror of f — the principal's PARAM before the include's
       VARIABLE -> G_INC wins. -->
  <xsl:param name="g" select="'G_PRIN'"/>
  <xsl:include href="inc6.xsl"/>

  <xsl:template match="/">
    <out>
      <a><xsl:value-of select="$a"/></a>
      <b><xsl:value-of select="$b"/></b>
      <c><xsl:value-of select="$c"/></c>
      <d><xsl:value-of select="$d"/></d>
      <e><xsl:value-of select="$e"/></e>
      <trip><xsl:value-of select="$trip"/></trip>
      <f><xsl:value-of select="$f"/></f>
      <g><xsl:value-of select="$g"/></g>
    </out>
  </xsl:template>
</xsl:stylesheet>