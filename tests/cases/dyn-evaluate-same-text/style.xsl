<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:dyn="http://exslt.org/dynamic" xmlns:saxon="http://icl.com/saxon" exclude-result-prefixes="dyn saxon">
<xsl:output indent="yes"/>
<!-- The same text at different places: the context, the variables and the prefixes are those of each call. -->
<xsl:template match="/r">
  <out>
    <xsl:for-each select="i">
      <xsl:variable name="v" select="@n * 10"/>
      <a at="{dyn:evaluate('position()')}" n="{dyn:evaluate('@n')}" v="{dyn:evaluate('$v')}" s="{saxon:evaluate('$v + position()')}"/>
    </xsl:for-each>
    <b xmlns:p="urn:1" n="{count(dyn:evaluate('//p:x'))}"/>
    <b xmlns:p="urn:2" n="{count(dyn:evaluate('//p:x'))}"/>
    <xsl:for-each select="i"><c><xsl:value-of select="count(dyn:map(//i, '. = 3'))"/>|<xsl:copy-of select="dyn:evaluate('1 +')"/></c></xsl:for-each>
    <!-- Every type against a string, on both sides. -->
    <xsl:variable name="f"><q>x</q></xsl:variable>
    <e><xsl:value-of select="concat(i = '3', '3' = i, i != '3', '3' != i, zz = '', '' != zz, $f = 'x', 'x' != $f)"/></e>
    <e><xsl:value-of select="concat(true() = 'a', '' = true(), false() = '', false() != '', 'a' != true())"/></e>
    <e><xsl:value-of select="concat(3 = '3.0', ' 3 ' = 3, 3 != 'x', number('x') = 'NaN', number('x') != 'NaN')"/></e>
    <e><xsl:value-of select="concat('a' = 'a', 'a' != 'a', 'a' = string(i), '3' = string(i[2]), string(i[2]) != '3')"/></e>
    <e><xsl:value-of select="concat(saxon:expression('1') = 'a', 'a' != saxon:expression('1'))"/></e>
    <e><xsl:for-each select="//node() | //@* | //namespace::*"><xsl:value-of select="concat('[', local-name(), ',', name(), ',', namespace-uri(), ']')"/></xsl:for-each></e>
    <e><xsl:value-of select="concat(local-name(zz), name(zz), namespace-uri(zz), local-name($f))"/></e>
    <e><xsl:value-of select="count(i[. = '3'][1] | i[@n > 1][position() &lt; 3][. != ''])"/></e>
  </out>
</xsl:template>
</xsl:stylesheet>
