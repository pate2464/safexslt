<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common"
                xmlns:p="urn:p">

<!-- mixed node-sets (fragment refs AND input refs in ONE node-set), namespace axes over a fragment, nested
     fragments, predicates whose operand is a fragment node-set. -->

<xsl:key name="kd" match="*" use="."/>
<xsl:key name="ka" match="a" use="@key"/>

<xsl:variable name="str" select="'fred'"/>
<xsl:variable name="rtf"><p:a key="k1" xml:lang="en">v1</p:a><b>v2</b></xsl:variable>
<xsl:variable name="empty" select="''"/>
<xsl:variable name="nested"><xsl:copy-of select="exsl:node-set($rtf)"/><xsl:copy-of select="exsl:node-set($str)"/></xsl:variable>

<xsl:template match="/">
  <out>
    <n1><xsl:value-of select="count(exsl:node-set($rtf)/namespace::*)"/></n1>
    <n2><xsl:value-of select="count(exsl:node-set($rtf)//namespace::*)"/></n2>
    <n3><xsl:for-each select="exsl:node-set($rtf)/namespace::*"><s><xsl:value-of select="name()"/></s></xsl:for-each></n3>
    <n4><xsl:value-of select="count(//namespace::*)"/></n4>
    <n5><xsl:value-of select="count(exsl:node-set($str) | exsl:node-set($str))"/></n5>
    <n6><xsl:value-of select="count(exsl:node-set($str) | //a | exsl:node-set($rtf))"/></n6>
    <n7><xsl:for-each select="exsl:node-set($str) | //a | exsl:node-set($rtf)"><s><xsl:value-of select="name()"/></s></xsl:for-each></n7>
    <n8><xsl:value-of select="count(exsl:node-set(''))"/></n8>
    <n9><xsl:value-of select="string(exsl:node-set(''))"/></n9>
    <n10><xsl:for-each select="exsl:node-set($nested)"><s><xsl:value-of select="name()"/>|<xsl:value-of select="."/></s></xsl:for-each></n10>
    <n11><xsl:value-of select="count(exsl:node-set($nested)//*)"/></n11>
    <n12><xsl:value-of select="count(//a[exsl:node-set($str)])"/></n12>
    <n13><xsl:value-of select="count(//a[exsl:node-set($rtf)//p:a])"/></n13>
    <n14><xsl:if test="exsl:node-set($str)">YES</xsl:if></n14>
    <n15><xsl:value-of select="not(exsl:node-set($str))"/></n15>
    <n16><xsl:value-of select="exsl:node-set($str) = 'fred'"/></n16>
    <n17><xsl:value-of select="exsl:node-set($str) = //a"/></n17>
    <n18><xsl:value-of select="//a[exsl:node-set($str) = 'fred']/@key"/></n18>
    <n19><xsl:for-each select="exsl:node-set($rtf)/*"><xsl:sort select="." data-type="text"/><s><xsl:value-of select="name()"/></s></xsl:for-each></n19>
    <n20><xsl:for-each select="exsl:node-set($rtf)"><xsl:sort select="." data-type="text"/><s><xsl:value-of select="name()"/></s></xsl:for-each></n20>
    <n21><xsl:for-each select="exsl:node-set($rtf)/p:a"><s><xsl:value-of select="key('ka','k1')"/></s></xsl:for-each></n21>
    <n22><xsl:for-each select="exsl:node-set($rtf)/*"><s><xsl:value-of select="key('kd','v1')"/></s></xsl:for-each></n22>
    <n23><xsl:apply-templates select="exsl:node-set($rtf)/p:a"><xsl:with-param name="w" select="exsl:node-set($str)"/></xsl:apply-templates></n23>
    <n24><xsl:copy-of select="exsl:node-set($rtf)/p:a" disable-output-escaping="yes"/></n24>
    <n25><xsl:for-each select="exsl:node-set($rtf)/p:a"><s><xsl:value-of select="@xml:lang"/></s></xsl:for-each></n25>
    <n26><xsl:element name="{name(exsl:node-set($rtf)/p:a)}"><xsl:value-of select="."/></xsl:element></n26>
    <n27><xsl:for-each select="exsl:node-set($rtf)/p:a"><s><xsl:value-of select="generate-id(.)"/></s></xsl:for-each></n27>
    <n28><xsl:value-of select="count(exsl:node-set($rtf)/p:a/ancestor::*)"/></n28>
    <n29><xsl:value-of select="count(exsl:node-set($rtf)/p:a/following::*)"/></n29>
    <n30><xsl:value-of select="count(exsl:node-set($rtf)/p:a/preceding-sibling::*)"/></n30>
    <n31><xsl:value-of select="count(exsl:node-set($rtf)//p:a/parent::p:a)"/></n31>
    <n32><xsl:for-each select="exsl:node-set($nested)//p:a"><s><xsl:value-of select="key('ka','k1')"/></s></xsl:for-each></n32>
  </out>
</xsl:template>

<xsl:template match="p:a">
  <xsl:param name="w"/>PA:<xsl:value-of select="$w"/>:<xsl:value-of select="namespace::*"/>
</xsl:template>

</xsl:stylesheet>