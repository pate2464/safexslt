<!-- Trees of variables and functions that end and make room for others: nothing of an old one may show up in a new one. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:exsl="http://exslt.org/common"
    xmlns:str="http://exslt.org/strings" xmlns:dyn="http://exslt.org/dynamic" xmlns:func="http://exslt.org/functions" xmlns:f="urn:f"
    extension-element-prefixes="exsl str dyn func" exclude-result-prefixes="f">
  <xsl:output indent="yes"/>
  <xsl:key name="k" match="q" use="@n"/>
  <xsl:variable name="global" select="str:tokenize('g1 g2')"/>
  <xsl:variable name="late" select="f:made('late')"/>

  <func:function name="f:made">
    <xsl:param name="name"/>
    <xsl:variable name="tree"><q n="{$name}"><xsl:value-of select="$name"/></q></xsl:variable>
    <func:result select="exsl:node-set($tree)/q"/>
  </func:function>
  <func:function name="f:content">
    <xsl:param name="name"/>
    <func:result><q n="{$name}">content</q></func:result>
  </func:function>
  <func:function name="f:first-result">
    <func:result select="f:made('kept')"/>
    <xsl:if test="f:made('other') = 'x' or count(str:tokenize('a b c')) = 9">never</xsl:if>
  </func:function>
  <func:function name="f:deep">
    <xsl:param name="n"/>
    <xsl:variable name="below" select="f:made($n)"/>
    <xsl:choose>
      <xsl:when test="$n = 0"><func:result select="$below"/></xsl:when>
      <xsl:otherwise><func:result select="$below | f:deep($n - 1)"/></xsl:otherwise>
    </xsl:choose>
  </func:function>
  <func:function name="f:same"><xsl:param name="nodes"/><func:result select="$nodes"/></func:function>

  <xsl:template match="q[@n][1]" mode="twice">[first <xsl:value-of select="."/>]</xsl:template>
  <xsl:template match="q" mode="twice">[<xsl:value-of select="."/>]</xsl:template>
  <xsl:template match="token" mode="named">
    <xsl:param name="p" select="str:split('d-e', '-')"/>
    <t><xsl:value-of select="."/>:<xsl:for-each select="$p"><xsl:value-of select="concat(., '/', last())"/></xsl:for-each></t>
  </xsl:template>

  <xsl:template match="/">
    <out>
      <xsl:for-each select="r/i">
        <xsl:variable name="i" select="."/>
        <xsl:variable name="tree"><q><xsl:if test="@n"><xsl:attribute name="n">x</xsl:attribute></xsl:if><xsl:value-of select="."/></q><q n="y"/></xsl:variable>
        <i id="{generate-id(exsl:node-set($tree)/q)}" same="{generate-id(exsl:node-set($tree)/q)}" token="{generate-id(str:tokenize('a'))}">
          <xsl:apply-templates select="exsl:node-set($tree)/q" mode="twice"/>
          <xsl:for-each select="exsl:node-set($tree)/q[1]"><k><xsl:value-of select="count(key('k', 'x'))"/></k></xsl:for-each>
        </i>
        <xsl:for-each select="str:tokenize('a b')">
          <xsl:variable name="t" select="."/>
          <xsl:for-each select="str:tokenize('1 2')"><n><xsl:value-of select="concat($i, $t, ., position(), last())"/></n></xsl:for-each>
          <xsl:value-of select="$t"/>
        </xsl:for-each>
      </xsl:for-each>
      <xsl:variable name="a" select="f:made('a')"/>
      <xsl:variable name="b" select="f:content('b')"/>
      <xsl:variable name="c" select="f:first-result()"/>
      <xsl:variable name="d" select="f:deep(5)"/>
      <xsl:variable name="e" select="f:same(f:same($a) | f:same(str:tokenize('s t')))"/>
      <xsl:variable name="m" select="dyn:map(str:tokenize('1 2 3'), '. * 2')"/>
      <xsl:for-each select="str:tokenize('x y z')"><xsl:value-of select="f:made(.)"/></xsl:for-each>
      <xsl:apply-templates select="str:tokenize('m n')" mode="named"/>
      <xsl:apply-templates select="str:tokenize('o')" mode="named"><xsl:with-param name="p" select="str:tokenize('w v')"/></xsl:apply-templates>
      <a><xsl:copy-of select="$a"/></a>
      <b><xsl:copy-of select="$b"/></b>
      <c><xsl:copy-of select="$c"/></c>
      <d><xsl:value-of select="count($d)"/><xsl:for-each select="$d"><xsl:sort select="." data-type="number"/><xsl:value-of select="concat(' ', .)"/></xsl:for-each></d>
      <e><xsl:value-of select="count($e)"/></e>
      <m><xsl:copy-of select="$m"/></m>
      <g><xsl:copy-of select="$global"/><xsl:copy-of select="$late"/></g>
    </out>
  </xsl:template>
</xsl:stylesheet>
