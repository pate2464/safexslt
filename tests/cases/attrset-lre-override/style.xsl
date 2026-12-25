<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:u="urn:u">
<xsl:attribute-set name="a"><xsl:attribute name="w">1</xsl:attribute><xsl:attribute name="c">red</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="b" use-attribute-sets="a"><xsl:attribute name="w">2</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="e"/>
<xsl:attribute-set name="p"><xsl:attribute name="w" namespace="urn:u">1</xsl:attribute><xsl:attribute name="z">Z</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="s"><xsl:attribute name="space" namespace="http://www.w3.org/XML/1998/namespace">preserve</xsl:attribute></xsl:attribute-set>
<xsl:template match="/">
<o><t xsl:use-attribute-sets="a" w="9"/><t w="9" xsl:use-attribute-sets="a"/><t xsl:use-attribute-sets="b" w="{1+6}"/><t xsl:use-attribute-sets="a" c="blue" w="8"/><t xsl:use-attribute-sets="a" z="9"/><t xsl:use-attribute-sets="e" w="9"/><t xsl:use-attribute-sets="nope a" w="9"/><t u:w="9" xsl:use-attribute-sets="p"/><t xsl:use-attribute-sets="p" w="9"/><t xml:space="9" xsl:use-attribute-sets="p"/><xsl:element name="el" use-attribute-sets="a"><xsl:attribute name="w">9</xsl:attribute><xsl:attribute name="q">Q</xsl:attribute></xsl:element><t xsl:use-attribute-sets="p"><xsl:attribute name="w">8</xsl:attribute></t><t xsl:use-attribute-sets="a"><xsl:attribute name="w">8</xsl:attribute><xsl:attribute name="q">Q</xsl:attribute></t></o>
</xsl:template>
</xsl:stylesheet>