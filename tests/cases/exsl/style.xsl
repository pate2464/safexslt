<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common"
                xmlns:kk="urn:k">

<!-- exsl -->

<xsl:key name="k" match="*" use="@key"/>
<xsl:key name="ka" match="a" use="b/@x"/>
<xsl:key name="kch" match="*" use="key('k', @key)"/>
<xsl:key name="kkk" match="*" use="@key" xmlns:kk="urn:k"/>

<xsl:variable name="f1"><a key="k1">v1</a><b key="k2">v2</b></xsl:variable>
<xsl:variable name="f2"><a key="k1"><b x="BV"/></a></xsl:variable>
<xsl:variable name="f3"><a key="only-frag">F</a></xsl:variable>
<xsl:variable name="ft">just text</xsl:variable>
<xsl:variable name="fs"><a key="k1">F1</a><a key="k1">F2</a></xsl:variable>
<xsl:variable name="fx"><!--c--><?pi data?><a key="k1">F</a></xsl:variable>
<xsl:variable name="gf"><a key="k1"><b key="k2">D</b></a></xsl:variable>

<xsl:template match="/">
  <out>
    <t1><xsl:for-each select="exsl:node-set($f1)"><r><xsl:value-of select="key('k','v1')"/></r></xsl:for-each></t1>
    <t2><xsl:for-each select="exsl:node-set($f1)"><r><xsl:value-of select="key('k','k1')"/></r></xsl:for-each></t2>
    <t3><xsl:for-each select="exsl:node-set($f3)"><r><xsl:value-of select="key('k','only-input')"/></r></xsl:for-each></t3>
    <t4><xsl:for-each select="exsl:node-set($f3)"><r2><xsl:value-of select="count(key('k','only-frag'))"/></r2></xsl:for-each></t4>
    <t5><xsl:for-each select="//a"><s><xsl:value-of select="key('k','only-input')"/></s></xsl:for-each></t5>
    <t6><xsl:for-each select="exsl:node-set($f2)"><r><xsl:value-of select="count(key('ka','BV'))"/></r></xsl:for-each></t6>
    <t7><xsl:for-each select="//a"><r2><xsl:value-of select="count(key('ka','BV'))"/></r2></xsl:for-each></t7>
    <t8><xsl:for-each select="exsl:node-set($f1)"><r><xsl:value-of select="key('kkk','k1')"/></r></xsl:for-each></t8>
    <t9><xsl:for-each select="exsl:node-set($f1)"><r><xsl:value-of select="key('kkk','k2')"/></r></xsl:for-each></t9>
    <t10><xsl:for-each select="exsl:node-set($fs)"><r><xsl:value-of select="key('k','F1')"/></r></xsl:for-each></t10>
    <t11><xsl:for-each select="exsl:node-set($fs)"><r2><xsl:value-of select="count(key('kch','v1'))"/></r2></xsl:for-each></t11>
    <t12><xsl:for-each select="exsl:node-set($fx)"><r><xsl:value-of select="key('k','k1')"/></r></xsl:for-each></t12>
    <t13><xsl:for-each select="exsl:node-set($fx)"><r2><xsl:value-of select="count(*)"/></r2></xsl:for-each></t13>
    <t14><xsl:for-each select="exsl:node-set($f1)/*/@key"><r><xsl:value-of select="key('k','k1')"/></r></xsl:for-each></t14>
    <t15><xsl:for-each select="//a/@key"><r2><xsl:value-of select="key('k','only-input')"/></r2></xsl:for-each></t15>
    <t16><xsl:for-each select="exsl:node-set($f1)"><r3><xsl:value-of select="key('k','k1')/text()"/></r3></xsl:for-each></t16>
    <t17><xsl:for-each select="exsl:node-set($gf)"><r><xsl:value-of select="key('k','k1')"/></r></xsl:for-each></t17>
    <t18><xsl:for-each select="//a"><r2><xsl:value-of select="key('k','only-input')"/></r2></xsl:for-each></t18>
    <t19><xsl:apply-templates select="exsl:node-set($gf)/a"/></t19>
    <t20><xsl:apply-templates select="exsl:node-set($f1)/a"/></t20>
    <t21><xsl:for-each select="exsl:node-set($ft)"><r><xsl:value-of select="key('k','k1')"/></r></xsl:for-each></t21>
    <t22><xsl:for-each select="exsl:node-set($ft)"><r2><xsl:value-of select="count(key('k','k1'))"/></r2></xsl:for-each></t22>
    <t23><xsl:for-each select="exsl:node-set($f1)"><r><xsl:value-of select="count(key('k','k1'))"/></r></xsl:for-each></t23>
    <t24><xsl:for-each select="exsl:node-set($f1)"><r3><xsl:value-of select="key('k','k1')/text()"/></r3></xsl:for-each></t24>
  </out>
</xsl:template>

<xsl:template match="a">
  A:<xsl:value-of select="key('k','k1')"/>:<xsl:apply-templates select="exsl:node-set($gf)/b"/>
</xsl:template>
<xsl:template match="b">B:<xsl:value-of select="key('k','k2')"/></xsl:template>

</xsl:stylesheet>