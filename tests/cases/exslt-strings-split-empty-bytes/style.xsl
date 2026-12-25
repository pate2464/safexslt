<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:str="http://exslt.org/strings"
  exclude-result-prefixes="str">

  <!-- the EMPTY-delimiter split is BYTE-wise (strings.c:178-188, `token++`), so non-ASCII input makes the
       oracle emit INVALID UTF-8 fragments on stdout — split('aé','') yields the raw bytes \xc3 and \xa9 as
       separate tokens. We carry each byte 0x80+ as a raw-marker String; collapse_raw_markers turns it back
       into the raw byte on every save path, so stdout is byte-identical. Controls: 'abc' (ASCII bytes need no
       encoding) and tokenize (CHARACTER-wise, é stays whole — strings.c:71-81). -->
  <xsl:template match="/">
    <out>
      copy:     <xsl:copy-of select="str:split('aé', '')"/>
      foreach:  <xsl:for-each select="str:split('aé', '')">[<xsl:value-of select="."/>]</xsl:for-each>
      index:    <xsl:copy-of select="str:split('aé', '')[2]"/>
      cjk:      <xsl:copy-of select="str:split('中', '')"/>
      ascii:    <xsl:copy-of select="str:split('abc', '')"/>
      tokenise: <xsl:copy-of select="str:tokenize('aé', '')"/>
    </out>
  </xsl:template>

</xsl:stylesheet>