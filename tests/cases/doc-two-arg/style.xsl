<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- the SECOND argument of document() supplies the base URI (functions.c:315-334). The base is
       xmlNodeGetBase(target->doc, target) over arg2's FIRST node, and :321-324 replaces an ATTRIBUTE or a
       processing-instruction target with its PARENT, because neither has a base of its own.

       data.xml sits at the case root and sub/data.xml one level down, and the
       input's <i> carries xml:base="sub/", so the base decides WHICH file is
       loaded: ROOTDATA vs SUBDATA. xalan/reluri/reluri10 only reaches the
       document-node shape, and no tests/cases case used this form at all. -->
  <xsl:template match="/">
    <r>
      <one-arg><xsl:value-of select="string(document('data.xml'))"/></one-arg>
      <arg-root><xsl:value-of select="string(document('data.xml', /))"/></arg-root>
      <arg-el><xsl:value-of select="string(document('data.xml', /i))"/></arg-el>
      <arg-attr><xsl:value-of select="string(document('data.xml', /i/@b))"/></arg-attr>
      <arg-pi><xsl:value-of select="string(document('data.xml', /i/processing-instruction()))"/></arg-pi>
      <arg-dotdot><xsl:value-of select="string(document('../data.xml', /i))"/></arg-dotdot>
    </r>
  </xsl:template>
</xsl:stylesheet>