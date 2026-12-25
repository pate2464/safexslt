<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:str="http://exslt.org/strings"
  exclude-result-prefixes="str">

  <!-- tokenize (strings.c:26-119) — splits on the CHARACTERS of the delimiter string and returns a fragment
       of <token> elements. Shapes oracle-probed first; they mirror exslt/strings tokenize.1-3 (date split,
       default \t\r\n space, consecutive-discard, empty delimiter = one token per character, empty string = no
       tokens). -->
  <xsl:template match="/">
    <out>
      avail:   <xsl:value-of select="function-available('str:tokenize')"/>
      date:    <xsl:copy-of select="str:tokenize('2001-06-03T11:40:23', '-T:')"/>
      default: <xsl:copy-of select="str:tokenize('date math str')"/>
      ws:      <xsl:copy-of select="str:tokenize('a&#x09;b&#x0A;c d')"/>
      consec:  <xsl:copy-of select="str:tokenize('/foo//bar/', '/')"/>
      multi:   <xsl:copy-of select="str:tokenize('aXXb', 'XY')"/>
      empty:   <xsl:copy-of select="str:tokenize('aé', '')"/>
      num:     <xsl:copy-of select="str:tokenize(123, '-')"/>
      node:    <xsl:copy-of select="str:tokenize(//doc, ' ')"/>
      count:   <xsl:value-of select="count(str:tokenize('', ' '))"/>
      foreach: <xsl:for-each select="str:tokenize('one two three', ' ')">[<xsl:value-of select="."/>]</xsl:for-each>
      first:   [<xsl:value-of select="str:tokenize('one two three', ' ')"/>]
      amp:     <xsl:copy-of select="str:tokenize('a&amp;b', '-')"/>
    </out>
  </xsl:template>

</xsl:stylesheet>