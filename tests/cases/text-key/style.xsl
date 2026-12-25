<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common">

<!-- text key -->

<xsl:key name="k" match="*" use="@key"/>
<xsl:key name="k2" match="a" use="@key"/>

<xsl:variable name="str" select="'fred'"/>
<xsl:variable name="rtf"><a key="k1">v1</a><b key="k2">v2</b></xsl:variable>

<xsl:template match="/">
  <out>
    <s1><xsl:for-each select="exsl:node-set($str)"><r><xsl:value-of select="key('k','k1')"/></r></xsl:for-each></s1>
    <s2><xsl:for-each select="exsl:node-set($str)"><r><xsl:value-of select="count(key('k','k1'))"/></r></xsl:for-each></s2>
    <s3><xsl:for-each select="exsl:node-set($str)"><r><xsl:value-of select="name()"/>|<xsl:value-of select="."/></r></xsl:for-each></s3>
    <s4><xsl:value-of select="count(exsl:node-set($str))"/></s4>
    <s5><xsl:value-of select="count(exsl:node-set($str)[1])"/></s5>
    <s6><xsl:value-of select="count(exsl:node-set($str) | //a)"/></s6>
    <s7><xsl:value-of select="count(exsl:node-set($str)//a)"/></s7>
    <s8><xsl:apply-templates select="exsl:node-set($str)"/></s8>
    <s9><xsl:copy-of select="exsl:node-set($str)"/></s9>
    <s10><xsl:for-each select="exsl:node-set($rtf)"><r><xsl:value-of select="key('k','k1')"/></r></xsl:for-each></s10>
    <s11><xsl:value-of select="count(exsl:node-set($rtf)/a)"/></s11>
    <s12><xsl:for-each select="exsl:node-set($rtf)/a"><r><xsl:value-of select="key('k','k1')"/></r></xsl:for-each></s12>
    <s13><xsl:value-of select="exsl:node-set(exsl:node-set($str))"/></s13>
    <s14><xsl:for-each select="exsl:node-set($str)"><r><xsl:value-of select="key('k2','k1')"/></r></xsl:for-each></s14>
  </out>
</xsl:template>

<xsl:template match="text()">TEXTNODE</xsl:template>

</xsl:stylesheet>