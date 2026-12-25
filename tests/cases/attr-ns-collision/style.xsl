<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- the ATTRIBUTE-COLLISION branch of acquire_result_ns (namespaces.c:502-521) — the in-scope declaration
       for the prefix has a DIFFERENT href, the target already carries an attribute bound to that prefix, and
       the href is nowhere in scope. libxslt then falls through to `declare_new_prefix` and generates `a_1`
       (skipping prefixes already in scope). -->
  <xsl:template match="/">
    <!-- c1: the C comment, verbatim — the href comes from the xmlns declared
         on the xsl:attribute itself → a generated prefix a_1. -->
    <!-- a_1 is declared on foo so c4's generated prefix must skip it → a_2. -->
    <foo xmlns:a="urn:test:a" xmlns:a_1="urn:test:z">
      <c1 a:a="val-a">
        <xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute>
      </c1>
      <!-- c2: the same branch through @namespace instead of an in-scope decl. -->
      <c2 a:a="val-a">
        <xsl:attribute name="a:c" namespace="urn:test:b">val-c</xsl:attribute>
      </c2>
      <!-- c3: two collisions on one target — the second must skip a_1 (now in
           scope) and generate a_2. -->
      <c3 a:a="val-a">
        <xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute>
        <xsl:attribute xmlns:a="urn:test:c" name="a:d">val-d</xsl:attribute>
      </c3>
      <!-- c4: declare_new_prefix's counter skips a_1 because an ANCESTOR
           already declares it → a_2. -->
      <c4 a:a="val-a">
        <xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute>
      </c4>
      <!-- c5: the prefix is itself a generated-looking name → ns_1_1. -->
      <c5 xmlns:ns_1="urn:test:a" ns_1:q="v">
        <xsl:attribute name="b" namespace="urn:test:b">val-b</xsl:attribute>
      </c5>
    </foo>
    <!-- d1: the href IS in scope (under prefix b) → xmlSearchNsByHref wins,
         no prefix is generated. -->
    <g1 xmlns:a="urn:test:a" xmlns:b="urn:test:b">
      <d1 a:a="val-a">
        <xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute>
      </d1>
    </g1>
    <!-- d2: the target carries NO attribute at all → a fresh declaration with
         the SAME prefix (it shadows the parent's). -->
    <g2 xmlns:a="urn:test:a">
      <d2>
        <xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute>
      </d2>
    </g2>
    <!-- d3: the in-scope declaration is on a GRANDPARENT — the ancestor-axis
         search still finds it, so the collision still happens. -->
    <g3 xmlns:a="urn:test:a">
      <mid>
        <d3 a:a="val-a">
          <xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute>
        </d3>
      </mid>
    </g3>
  </xsl:template>
</xsl:stylesheet>