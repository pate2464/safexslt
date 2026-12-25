<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:str="http://exslt.org/strings"
  exclude-result-prefixes="str">

  <!-- replace (strings.c:597-812) — the argument types are PER-ARGUMENT (a string OR a node-set for search
       and replace, :613-630), the longest-match-wins scan (:723-762) with the `i_empty` insertion rule
       (:737-745), and the result is a fragment holding ONE TEXT node (`exsltStrReturnString`, :555-586).
       Every shape was oracle-probed first; the first block mirrors libxslt's own
       tests/exslt/strings/replace.1. -->
  <xsl:variable name="x" select="doc/strings/x"/>
  <xsl:variable name="y" select="doc/strings/y"/>
  <xsl:variable name="from" select="doc/strings/from"/>
  <xsl:variable name="to" select="doc/strings/to"/>
  <xsl:variable name="p" select="doc/strings/p"/>
  <xsl:variable name="q" select="doc/strings/q"/>
  <xsl:variable name="e" select="doc/strings/e"/>
  <xsl:variable name="s" select="doc/strings/s"/>
  <xsl:variable name="r" select="doc/strings/r"/>
  <xsl:variable name="rtf1">b</xsl:variable>
  <xsl:variable name="rtf2">X</xsl:variable>
  <xsl:variable name="rtf3">abc</xsl:variable>

  <xsl:template match="/">
    <out>;
      avail:    <xsl:value-of select="function-available('str:replace')"/>
      nodes:    <xsl:value-of select="count(str:replace('a', 'b', 'c'))"/>
      text:     <xsl:value-of select="count(str:replace('a', 'b', 'c')/self::text())"/>
      string:   <xsl:value-of select="str:replace('a', 'b', 'c')/self::text()"/>

      simple:   <xsl:copy-of select="str:replace('a, simple, list', ', ', '-')"/>
      prefix:   <xsl:copy-of select="str:replace('a, simple, list', 'a, ', 'the ')"/>
      tail:     <xsl:copy-of select="str:replace('a, simple, list', 'list', 'array')"/>
      each:     <xsl:copy-of select="str:replace('a, simple, list', 'i', 'I')"/>
      empty:    <xsl:copy-of select="str:replace('a, simple, list', ', ', '')"/>

      ns-two:   <xsl:copy-of select="str:replace('fee, fi, fo, fum', $x, $y)"/>
      ns-one:   <xsl:copy-of select="str:replace('fee, fi, fo, fum', $x, 'j')"/>
      dollar:   <xsl:copy-of select="str:replace('Price is $1.10', $from, $to)"/>

      empt-str: <xsl:copy-of select="str:replace('foo', '', 'baz')"/>
      empt-off: <xsl:copy-of select="str:replace('foo', '', '')"/>
      empt-X:   <xsl:copy-of select="str:replace('foo', '', 'X')"/>
      empt-mb:  <xsl:copy-of select="str:replace('aé', '', 'X')"/>
      empt-node:<xsl:copy-of select="str:replace('abc', $e, 'X')"/>

      longest:  <xsl:copy-of select="str:replace('abc', $s, $r)"/>
      p-q:      <xsl:copy-of select="str:replace('abc', $p, $q)"/>
      p-only:   <xsl:copy-of select="str:replace('abc', $p, 'Z')"/>
      q-only:   <xsl:copy-of select="str:replace('abc', 'b', $q)"/>
      p-short:  <xsl:copy-of select="str:replace('abc', $p, //strings/q[1])"/>

      ns-empty: <xsl:copy-of select="str:replace('abc', str:tokenize('', ' '), 'X')"/>
      r-empty:  <xsl:copy-of select="str:replace('abc', 'b', str:tokenize('', ' '))"/>

      rtf-s:    <xsl:copy-of select="str:replace('abc', $rtf1, 'X')"/>
      rtf-r:    <xsl:copy-of select="str:replace('abc', 'b', $rtf2)"/>
      rtf-str:  <xsl:copy-of select="str:replace($rtf3, 'b', 'X')"/>

      none:     <xsl:copy-of select="str:replace('abc', 'z', 'X')"/>
      overlap:  <xsl:copy-of select="str:replace('aaa', 'aa', 'X')"/>
      rescan:   <xsl:copy-of select="str:replace('abc', 'b', 'bb')"/>
      toolong:  <xsl:copy-of select="str:replace('ab', 'abc', 'X')"/>
      nosrc:    <xsl:copy-of select="str:replace('', 'a', 'X')"/>
      num:      <xsl:copy-of select="str:replace(12.5, '.5', 'X')"/>
      bool:     <xsl:copy-of select="str:replace(true(), 'r', 'X')"/>
      node:     <xsl:copy-of select="str:replace(doc/strings/p[1], 'a', 'X')"/>
      mb:       <xsl:copy-of select="str:replace('aé', 'é', 'X')"/>
      esc:      <xsl:copy-of select="str:replace('a&amp;b', '&amp;', '&lt;')"/>
    </out>
  </xsl:template>

</xsl:stylesheet>