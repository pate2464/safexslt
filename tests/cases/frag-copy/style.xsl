<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common"
                xmlns:p="urn:p">

<!-- copying and sorting fragment nodes, nested fragments, and a fragment context node under the default
     rules. -->

<xsl:variable name="str" select="'fred'"/>
<xsl:variable name="rtf"><p:a key="k1" xml:lang="en"><!--c--><?pi d?><e>t&amp;lt</e></p:a></xsl:variable>
<xsl:variable name="l1"><xsl:copy-of select="exsl:node-set($rtf)"/></xsl:variable>
<xsl:variable name="l2"><xsl:for-each select="exsl:node-set($l1)"><xsl:copy-of select="."/></xsl:for-each></xsl:variable>
<xsl:variable name="l3"><xsl:for-each select="exsl:node-set($l2)"><xsl:copy-of select="."/></xsl:for-each></xsl:variable>

<xsl:template match="/">
  <out>
    <c1><xsl:for-each select="exsl:node-set($rtf)"><xsl:copy-of select="."/></xsl:for-each></c1>
    <c2><xsl:for-each select="exsl:node-set($rtf)/*"><xsl:copy select="."/></xsl:for-each></c2>
    <c3><xsl:for-each select="exsl:node-set($rtf)/*/*"><xsl:copy select="."/></xsl:for-each></c3>
    <c4><xsl:for-each select="exsl:node-set($rtf)/*/@*"><xsl:copy select="."/></xsl:for-each></c4>
    <c5><xsl:for-each select="exsl:node-set($rtf)/*//comment()"><xsl:copy select="."/></xsl:for-each></c5>
    <c6><xsl:for-each select="exsl:node-set($rtf)/*//processing-instruction()"><xsl:copy select="."/></xsl:for-each></c6>
    <c7><xsl:for-each select="exsl:node-set($rtf)/*/*"><xsl:copy-of select="." disable-output-escaping="yes"/></xsl:for-each></c7>
    <c8><xsl:for-each select="exsl:node-set($str)"><xsl:copy select="."/></xsl:for-each></c8>
    <c9><xsl:for-each select="exsl:node-set($l3)"><s><xsl:value-of select="name()"/>|<xsl:value-of select="count(.)"/></s></xsl:for-each></c9>
    <c10><xsl:value-of select="count(exsl:node-set($l3)//*)"/></c10>
    <c11><xsl:for-each select="exsl:node-set($rtf)/* | //a"><xsl:sort select="name()"/><s><xsl:value-of select="name()"/></s></xsl:for-each></c11>
    <c12><xsl:for-each select="//a"><xsl:sort select="exsl:node-set($str)"/><s><xsl:value-of select="@key"/></s></xsl:for-each></c12>
    <c13><xsl:for-each select="exsl:node-set($rtf)/*"><xsl:sort select="exsl:node-set($str)"/><s><xsl:value-of select="name()"/></s></xsl:for-each></c13>
    <c14><xsl:for-each select="exsl:node-set($str)"><xsl:choose><xsl:when test="."><yes/></xsl:when><xsl:otherwise><no/></xsl:otherwise></xsl:choose></xsl:for-each></c14>
    <c15><xsl:apply-templates select="exsl:node-set($str)"/></c15>
    <c16><xsl:for-each select="exsl:node-set($rtf)/*"><xsl:apply-templates select="." mode="m"/></xsl:for-each></c16>
    <c17><xsl:value-of select="count(exsl:node-set($rtf)/*[@key='k1'])"/></c17>
    <c18><xsl:value-of select="count(exsl:node-set($rtf)//p:e)"/></c18>
    <c19><xsl:for-each select="exsl:node-set($rtf)/*"><xsl:copy-of select="@*"/><s/></xsl:for-each></c19>
    <c20><xsl:value-of select="string(exsl:node-set($l2))"/></c20>
  </out>
</xsl:template>

<xsl:template match="p:e" mode="m">ME:<xsl:value-of select="."/></xsl:template>
<xsl:template match="text()"/>

</xsl:stylesheet>