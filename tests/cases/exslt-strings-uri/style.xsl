<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:str="http://exslt.org/strings"
  exclude-result-prefixes="str">

  <!-- encode-uri / decode-uri shapes the corpus does not cover. xmlURIEscapeStr (2.11.9 uri.c:1690): the pass
       set is '@' + IS_UNRESERVED (alnum + "-_.!~*'()") + the exception list, everything else an UPPERCASE %XX
       per BYTE. -->
  <xsl:template match="/">
    <out>
      avail: <xsl:value-of select="function-available('str:encode-uri')"/>
      all:      <xsl:value-of select="str:encode-uri('a b/c?d=e&amp;f g', true())"/>
      reserved: <xsl:value-of select="str:encode-uri('a b/c?d=e&amp;f g', false())"/>
      mark:     <xsl:value-of select="str:encode-uri('-_.!~*()', true())"/>
      at:       <xsl:value-of select="str:encode-uri('@%20', true())"/>
      empty:    [<xsl:value-of select="str:encode-uri('', true())"/>]
      node:     <xsl:value-of select="str:encode-uri(//doc, true())"/>
      round:    <xsl:value-of select="str:decode-uri(str:encode-uri('a b ã 中', true()))"/>
      trailing: <xsl:value-of select="str:decode-uri('a%4')"/>
      bad-utf8: [<xsl:value-of select="str:decode-uri('%FF')"/>]
      enc-ok:   <xsl:value-of select="str:encode-uri('a b', true(), 'UTF-8')"/>
      dec-ok:   <xsl:value-of select="str:decode-uri('a%20b', 'UTF-8')"/>
    </out>
  </xsl:template>

</xsl:stylesheet>