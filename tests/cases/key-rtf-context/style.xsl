<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                              xmlns:lx="http://xmlsoft.org/XSLT/namespace">

  <!-- key() whose CONTEXT NODE is a Result Tree Fragment.

       The task assumed this was unreachable until exsl:node-set. -->
  <xsl:key name="k" match="*" use="@n"/>

  <!-- a GLOBAL fragment: registered persistent, never reclaimed -->
  <xsl:variable name="glob"><entry n="XML">GLOBAL</entry></xsl:variable>

  <xsl:template match="/doc">
    <out>
      <xsl:variable name="v"><entry n="XML">FRAG</entry></xsl:variable>
      <xsl:variable name="w"><entry n="Y">W</entry></xsl:variable>

      <!-- 1. a fragment context node keys the FRAGMENT, not the input -->
      <a><xsl:for-each select="lx:node-set($v)"><xsl:value-of select="key('k','XML')"/></xsl:for-each></a>
      <!-- 2. the INPUT's own table is untouched by (1) -->
      <b><xsl:value-of select="key('k','XML')"/></b>
      <!-- 3. a global fragment gets its own table -->
      <c><xsl:for-each select="lx:node-set($glob)"><xsl:value-of select="key('k','XML')"/></xsl:for-each></c>
      <!-- 4. a value the fragment lacks is empty THERE although the input has it -->
      <d><xsl:for-each select="lx:node-set($v)"><xsl:value-of select="key('k','NOPE')"/>[<xsl:value-of select="count(key('k','XML'))"/>]</xsl:for-each></d>
      <!-- 5. two fragments, one key name: independent tables -->
      <e><xsl:for-each select="lx:node-set($v)"><xsl:value-of select="key('k','Y')"/></xsl:for-each>|<xsl:for-each select="lx:node-set($w)"><xsl:value-of select="key('k','Y')"/></xsl:for-each></e>
      <!-- 6. an ATTRIBUTE context node inside the fragment -->
      <f><xsl:for-each select="lx:node-set($v)/entry/@n"><xsl:value-of select="key('k','XML')"/></xsl:for-each></f>
      <!-- 7. a fragment with no element at all -->
      <xsl:variable name="t">text only</xsl:variable>
      <g><xsl:for-each select="lx:node-set($t)"><xsl:value-of select="count(key('k','XML'))"/></xsl:for-each></g>
      <!-- 8. DocId reuse: each item's fragment is reclaimed and its id comes
        back, so each item must build a FRESH table — the counts below are
        100 / 010 / 001, not a stale 100 three times. -->
      <xsl:apply-templates select="item"/>
      <!-- 9. a key-MATCH template over a fragment node (the xsltComputeAllKeys
        path): the fragment's entry takes the PLAIN template, the input's takes
        the key template — pattern.c:2243-2250 keys ctxt->document (the INPUT) -->
      <xsl:apply-templates select="lx:node-set($v)/entry" mode="km"/>
      <xsl:apply-templates select="entry" mode="km"/>
    </out>
  </xsl:template>

  <xsl:template match="item">
    <xsl:variable name="v"><entry n="X{position()}">ITEM</entry></xsl:variable>
    <i><xsl:for-each select="lx:node-set($v)"><xsl:value-of select="count(key('k','X1'))"/><xsl:value-of select="count(key('k','X2'))"/><xsl:value-of select="count(key('k','X3'))"/></xsl:for-each></i>
  </xsl:template>

  <xsl:template match="key('k','XML')" mode="km"><KM1/></xsl:template>
  <xsl:template match="entry" mode="km"><KM2><xsl:value-of select="key('k','XML')"/></KM2></xsl:template>

</xsl:stylesheet>