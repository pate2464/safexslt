<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:set="http://exslt.org/sets" exclude-result-prefixes="set">
  <xsl:output indent="yes"/>
  <xsl:key name="k" match="*" use="@id"/>
  <xsl:template match="/">
    <o>
      <s><xsl:for-each select="set:leading(/r/namespace::*, /r/namespace::*[2])"><i n="{name()}"/></xsl:for-each></s>
      <s><xsl:for-each select="set:trailing(/r/namespace::*, /r/namespace::*[2])"><i n="{name()}"/></xsl:for-each></s>
      <s><xsl:for-each select="set:leading(/r/*|/r/namespace::*, /r/namespace::*[2])"><i n="{name()}"/></xsl:for-each></s>
      <s><xsl:for-each select="set:trailing(/r/*|/r/namespace::*, /r/namespace::*[2])"><i n="{name()}"/></xsl:for-each></s>
      <s><xsl:for-each select="set:leading(/r/namespace::*[2], /r/namespace::*[2])"><i n="{name()}"/></xsl:for-each></s>
      <s><xsl:for-each select="set:trailing(/r/namespace::*[2], /r/namespace::*[2])"><i n="{name()}"/></xsl:for-each></s>
      <s><xsl:for-each select="set:leading(/r/namespace::*, /r/b)"><i n="{name()}"/></xsl:for-each></s>
      <s><xsl:for-each select="set:trailing(/r/namespace::*, /r/b)"><i n="{name()}"/></xsl:for-each></s>
      <s><xsl:for-each select="set:leading(/r/*|/r/namespace::*, /r/c)"><i n="{name()}"/></xsl:for-each></s>
      <s><xsl:for-each select="set:trailing(/r/*|/r/namespace::*, /r/c)"><i n="{name()}"/></xsl:for-each></s>
      <k><xsl:value-of select="name(key(/r/namespace::p, 'u'))"/></k>
      <d><xsl:value-of select="name(document('', /r/namespace::p)/*)"/></d>
      <d><xsl:value-of select="name(document('', /r/namespace::*)/*)"/></d>
      <xsl:for-each select="//@*|/r/namespace::*">
        <n of="{name()}"><xsl:number count="@*|*" level="multiple"/>,<xsl:number count="@*"/>,<xsl:number level="any" count="node()|@*"/></n>
      </xsl:for-each>
    </o>
  </xsl:template>
</xsl:stylesheet>
