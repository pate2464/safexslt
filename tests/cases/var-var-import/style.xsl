<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="xml" indent="no"/>

  <!-- guard: variable+variable across the IMPORT chain is NOT a redefinition. The two declarations live in
       different STYLES (an imported doc is parsed as its own style, xslt.c:6565), so the registration check
       (per style, variables.c:1405-1416) does not fire; at eval the import is walked AFTER the principal
       (variables.c:1287/:1338) and its variable finds the hash entry — but `elem->comp->inst->doc ==
       def->comp->inst->doc` FAILS (the documents differ, variables.c:1326-1328: "Redefinition of variables
       from a different stylesheet should not generate a message") -> ACCEPTED, and the principal wins
       (first-wins across the chain, general/bug-62). The mirror of include-var-var, which the oracle REJECTS. -->

  <xsl:import href="imp.xsl"/>
  <xsl:variable name="v" select="'P'"/>

  <xsl:template match="/">
    <out><xsl:value-of select="$v"/></out>
  </xsl:template>
</xsl:stylesheet>