<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:crypto="http://exslt.org/crypto"
    exclude-result-prefixes="crypto">
<xsl:output indent="yes"/>
<xsl:template match="/">
  <r>
    <fa-enc><xsl:value-of select="function-available('crypto:rc4_encrypt')"/></fa-enc>
    <fa-dec><xsl:value-of select="function-available('crypto:rc4_decrypt')"/></fa-dec>
    <ea-enc><xsl:value-of select="element-available('crypto:rc4_encrypt')"/></ea-enc>
    <ea-dec><xsl:value-of select="element-available('crypto:rc4_decrypt')"/></ea-dec>
    <enc1><xsl:value-of select="crypto:rc4_encrypt('open_sesame','Ali Baba and the forty thieves')"/></enc1>
    <enc2><xsl:value-of select="crypto:rc4_encrypt('open_sesame','secret')"/></enc2>
    <enc3><xsl:value-of select="crypto:rc4_encrypt('hello','secret')"/></enc3>
    <enc4><xsl:value-of select="crypto:rc4_encrypt(/doc/n, /doc/d)"/></enc4>
    <enc5><xsl:value-of select="crypto:rc4_encrypt('key',42)"/></enc5>
    <enc6><xsl:value-of select="crypto:rc4_encrypt('key',true())"/></enc6>
    <empty-key><xsl:value-of select="crypto:rc4_encrypt('','data')"/></empty-key>
    <dec-empty-key><xsl:value-of select="crypto:rc4_decrypt('','ab')"/></dec-empty-key>
    <round><xsl:value-of select="crypto:rc4_decrypt('open_sesame', crypto:rc4_encrypt('open_sesame','Ali Baba and the forty thieves'))"/></round>
    <odd-hex><xsl:value-of select="crypto:rc4_decrypt('open_sesame','abc')"/></odd-hex>
    <non-hex><xsl:value-of select="crypto:rc4_decrypt('key','zz')"/></non-hex>
    <upper-hex><xsl:value-of select="crypto:rc4_decrypt('key','FF')"/></upper-hex>
    <nul-trunc><xsl:value-of select="crypto:rc4_decrypt('KKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKKK','00ffff')"/></nul-trunc>
    <long-str><xsl:value-of select="crypto:rc4_encrypt('k','The quick brown fox jumps over the lazy dog and then a little more text so the message crosses a 64 byte block boundary and keeps going.')"/></long-str>
    <utf-str><xsl:value-of select="crypto:rc4_encrypt('k','Привет, Мир!')"/></utf-str>
    <round2><xsl:value-of select="crypto:rc4_decrypt('k', crypto:rc4_encrypt('k','Привет, Мир!'))"/></round2>
  </r>
</xsl:template>
</xsl:stylesheet>