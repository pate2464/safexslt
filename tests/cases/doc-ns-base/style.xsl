<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="xml" indent="no"/>

  <!-- which node supplies document()'s BASE URI. libxslt (functions.c:234-262) pushes, per node of a NODE-SET
       first argument, the node ITSELF when there is one argument and a COPY of the second argument when there
       are two — so with two arguments EVERY node bases on arg 2, and with one it bases on itself.

       The marker files say which directory served the load: AC/AD under A/,
       BC under B/, IN_C/IN_D at the top level. The stylesheet and the input both
       sit in this directory, so a base taken from the wrong place is visible in
       the output rather than accidentally correct. -->

  <xsl:template match="/">
    <out>
      <!-- TWO arguments, node-set first (reluri10): both nodes base on A/. -->
      <two-args>
        <xsl:for-each select="document(/doc/fnlist/fn, document('A/b1.xml'))">
          <v><xsl:value-of select="/*/v"/></v>
        </xsl:for-each>
      </two-args>
      <!-- ONE argument, node-set first (reluri11): the node's OWN base, A/. -->
      <one-arg><xsl:value-of select="document(document('A/b1.xml')/*/fn)/*/v"/></one-arg>
      <!-- TWO arguments, string first (reluri09): arg 2's base, A/. -->
      <str-two-args><xsl:value-of select="document('C/x.xml', document('A/b1.xml'))/*/v"/></str-two-args>
      <!-- TWO arguments, node-set first, EMPTY second: falls through to the
           instruction's base, which xml:base moves to B/. -->
      <wrap xml:base="B/"><empty-second><xsl:value-of select="document(/doc/fnlist/fn[1], /missing)/*/v"/></empty-second></wrap>
      <!-- TWO arguments, node-set first, second arg from the INPUT: arg 2 wins
           over the first node's own base (A/ would give AC). -->
      <in-second><xsl:value-of select="document(document('A/b1.xml')/*/fn, /doc/other)/*/v"/></in-second>
      <!-- ONE argument, string first: the instruction's base. -->
      <str-one-arg><xsl:value-of select="document('C/x.xml')/*/v"/></str-one-arg>
    </out>
  </xsl:template>
</xsl:stylesheet>