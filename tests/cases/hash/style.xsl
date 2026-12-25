<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:crypto="http://exslt.org/crypto"
    exclude-result-prefixes="crypto">
<xsl:output indent="yes"/>
<xsl:template match="/">
  <r>
    <fa-md4><xsl:value-of select="function-available('crypto:md4')"/></fa-md4>
    <fa-md5><xsl:value-of select="function-available('crypto:md5')"/></fa-md5>
    <fa-sha1><xsl:value-of select="function-available('crypto:sha1')"/></fa-sha1>
    <elem-md5><xsl:value-of select="element-available('crypto:md5')"/></elem-md5>
    <elem-unknown><xsl:value-of select="element-available('crypto:jabberwocky')"/></elem-unknown>
    <abc-md4><xsl:value-of select="crypto:md4('abc')"/></abc-md4>
    <abc-md5><xsl:value-of select="crypto:md5('abc')"/></abc-md5>
    <abc-sha1><xsl:value-of select="crypto:sha1('abc')"/></abc-sha1>
    <empty-md4><xsl:value-of select="crypto:md4('')"/></empty-md4>
    <empty-md5><xsl:value-of select="crypto:md5('')"/></empty-md5>
    <empty-sha1><xsl:value-of select="crypto:sha1('')"/></empty-sha1>
    <node-md5><xsl:value-of select="crypto:md5(/doc/node)"/></node-md5>
    <number-md5><xsl:value-of select="crypto:md5(42)"/></number-md5>
    <bool-sha1><xsl:value-of select="crypto:sha1(true())"/></bool-sha1>
    <long-md5><xsl:value-of select="crypto:md5('The quick brown fox jumps over the lazy dog, and then a little more text so the message crosses a 64 byte block boundary and keeps going.')"/></long-md5>
    <long-sha1><xsl:value-of select="crypto:sha1('The quick brown fox jumps over the lazy dog, and then a little more text so the message crosses a 64 byte block boundary and keeps going.')"/></long-sha1>
    <utf-md5><xsl:value-of select="crypto:md5('Привет, Мир!')"/></utf-md5>
  </r>
</xsl:template>
</xsl:stylesheet>