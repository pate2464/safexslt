<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common">

<!-- the engine walks a NODESET whose nodes live in a fragment document. exsl:node-set hands back Value::Nodes
     over fragment refs (the rejection arms only reject Value::Rtf), so every walk must dispatch through the
     owning tree. -->

<xsl:key name="k" match="*" use="@key"/>
<xsl:variable name="str" select="'fred'"/>
<xsl:variable name="str2" select="'barney'"/>
<xsl:variable name="rtf"><a key="k1" id="i1">v1</a><b key="k2">v2</b></xsl:variable>
<xsl:variable name="rtftext">just text</xsl:variable>

<xsl:template match="/">
  <out>
    <a1><xsl:value-of select="count(exsl:node-set($str)//*)"/></a1>
    <a2><xsl:value-of select="count(exsl:node-set($str)/@*)"/></a2>
    <a3><xsl:value-of select="count(exsl:node-set($str)/ancestor::*)"/></a3>
    <a4><xsl:value-of select="count(exsl:node-set($str)/parent::*)"/></a4>
    <a5><xsl:value-of select="count(exsl:node-set($str)/following::*)"/></a5>
    <a6><xsl:value-of select="count(exsl:node-set($str)/preceding::*)"/></a6>
    <a7><xsl:value-of select="count(exsl:node-set($str)/following-sibling::*)"/></a7>
    <a8><xsl:value-of select="count(exsl:node-set($str)[last()])"/></a8>
    <a9><xsl:value-of select="string-length(exsl:node-set($str))"/></a9>
    <a10><xsl:value-of select="exsl:object-type(exsl:node-set($str))"/></a10>
    <a11><xsl:value-of select="count(exsl:node-set($str) | exsl:node-set($str2))"/></a11>
    <a12><xsl:value-of select="count(exsl:node-set($rtf)/@*)"/></a12>
    <a13><xsl:value-of select="count(exsl:node-set($rtf)//*)"/></a13>
    <a14><xsl:value-of select="count(exsl:node-set($rtf)/descendant-or-self::node())"/></a14>
    <a15><xsl:value-of select="generate-id(exsl:node-set($rtf)/a)"/></a15>
    <a16><xsl:for-each select="exsl:node-set($str)"><r><xsl:value-of select="current()"/></r></xsl:for-each></a16>
    <a17><xsl:apply-templates select="exsl:node-set($str)" mode="m"/></a17>
    <a18 attr="{exsl:node-set($str)}"><xsl:value-of select="@attr"/></a18>
    <a20><xsl:value-of select="count(exsl:node-set($rtftext)/node())"/></a20>
    <a21><xsl:for-each select="exsl:node-set($rtf)/*"><xsl:sort select="@key"/><s><xsl:value-of select="@key"/></s></xsl:for-each></a21>
    <a22><xsl:value-of select="count(exsl:node-set($rtf)/*[2])"/></a22>
    <a23><xsl:value-of select="exsl:node-set(exsl:node-set($str))"/></a23>
    <a24><xsl:value-of select="count(exsl:node-set($rtf)//b/parent::*)"/></a24>
    <a25><xsl:value-of select="id('i1')"/></a25>
    <a27><xsl:for-each select="exsl:node-set($str)"><xsl:copy-of select="key('k','k1')"/></xsl:for-each></a27>
    <a28><xsl:value-of select="count(exsl:node-set($rtf) | //a)"/></a28>
    <a29><xsl:for-each select="//a"><xsl:sort select="exsl:node-set($str)"/><s><xsl:value-of select="@key"/></s></xsl:for-each></a29>
    <a30><xsl:value-of select="exsl:node-set($rtf)//a/text()"/></a30>
  </out>
</xsl:template>

<xsl:template match="text()" mode="m">MT:<xsl:value-of select="."/></xsl:template>
<xsl:template match="*"/>

</xsl:stylesheet>