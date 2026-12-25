<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:str="http://exslt.org/strings"
  exclude-result-prefixes="str">

  <!-- split (strings.c:130-225) — splits on the delimiter SUBSTRING, case-INSENSITIVELY (xmlStrncasecmp,
       2.11.9 xmlstring.c:289), byte-wise walk; empty delimiter = one token per BYTE. Shapes oracle-probed:
       split('a','ab') and split('aaa','aa') keep the tail token. Mirrors exslt/strings split.1. -->
  <xsl:template match="/">
    <out>
      avail:   <xsl:value-of select="function-available('str:split')"/>
      comma:   <xsl:copy-of select="str:split('a, simple, list', ', ')"/>
      default: <xsl:copy-of select="str:split('data math str')"/>
      bytes:   <xsl:copy-of select="str:split('foobar', '')"/>
      dashes:  <xsl:copy-of select="str:split('-*- hello - world -*-', '-')"/>
      amp:     <xsl:copy-of select="str:split('data &amp;math str;')"/>
      case:    <xsl:copy-of select="str:split('AxBx', 'x')"/>
      short:   <xsl:copy-of select="str:split('a', 'ab')"/>
      overlap: <xsl:copy-of select="str:split('aaa', 'aa')"/>
      consec:  <xsl:copy-of select="str:split('a,,b', ',')"/>
      empty:   <xsl:copy-of select="str:split('', ',')"/>
      num:     <xsl:copy-of select="str:split(12.5)"/>
      node:    <xsl:copy-of select="str:split(//doc, ' ')"/>
      count:   <xsl:value-of select="count(str:split('a b c', ' '))"/>
    </out>
  </xsl:template>

</xsl:stylesheet>