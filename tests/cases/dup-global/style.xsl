<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:p">
  <xsl:output method="xml" indent="no"/>

  <!-- a global xsl:param / xsl:variable declared TWICE under the same name. libxslt PREPENDS each
       registration (variables.c:1419-1420), so style->variables is REVERSE document order and
       xsltEvalGlobalVariables (variables.c:1299-1336) fills ctxt->globalVars from the head — the LAST
       declaration of a (name, ns_uri) reaches the hash first and WINS. xalan/variableerr10 (param,param) and
       variableerr11 (param,variable) both emit the SECOND value.

       Only ACCEPTED shapes live here: variable+param and variable+variable are REJECTED by libxslt (the whole
       transform fails), so they stay out of this single-stylesheet case. Each shape uses a DISTINCT name so
       the shapes do not interact. -->

  <!-- shape 1: param, param -> the LAST (XYZ) wins (variableerr10). -->
  <xsl:param name="pp" select="'ABC'"/>
  <xsl:param name="pp" select="'XYZ'"/>

  <!-- shape 2: param, variable -> the LAST (the variable, XYZ) wins
       (variableerr11). The registration check flags only variable+variable
       (variables.c:1407), so param+variable is accepted. -->
  <xsl:param name="pv" select="'ABC'"/>
  <xsl:variable name="pv" select="'XYZ'"/>

  <!-- shape 3: three params -> the LAST (3) wins. -->
  <xsl:param name="trip" select="'1'"/>
  <xsl:param name="trip" select="'2'"/>
  <xsl:param name="trip" select="'3'"/>

  <!-- shape 4: namespaced duplicates. The hash is keyed by (name, ns_uri), so
       p:np and the unprefixed np are INDEPENDENT keys; each pair's LAST wins. -->
  <xsl:param name="p:np" select="'A1'"/>
  <xsl:param name="p:np" select="'A2'"/>
  <xsl:param name="np" select="'B1'"/>
  <xsl:param name="np" select="'B2'"/>

  <!-- shape 5: a LATER param overriding an EARLIER variable of the same name
       is the variableerr12 shape — REJECTED by libxslt. Kept OUT. Instead: an
       earlier variable and a LATER variable of a DIFFERENT name coexist. -->
  <xsl:variable name="va" select="'A'"/>
  <xsl:variable name="vb" select="'B'"/>

  <xsl:template match="/">
    <out>
      <pp><xsl:value-of select="$pp"/></pp>
      <pv><xsl:value-of select="$pv"/></pv>
      <trip><xsl:value-of select="$trip"/></trip>
      <pnp><xsl:value-of select="$p:np"/></pnp>
      <np><xsl:value-of select="$np"/></np>
      <va><xsl:value-of select="$va"/></va>
      <vb><xsl:value-of select="$vb"/></vb>
    </out>
  </xsl:template>
</xsl:stylesheet>