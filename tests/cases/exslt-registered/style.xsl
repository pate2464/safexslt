<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:set="http://exslt.org/sets"
  xmlns:str="http://exslt.org/strings"
  xmlns:math="http://exslt.org/math"
  exclude-result-prefixes="set str math">

  <!-- Two things the unit tests cannot see are pinned here

       * `function-available()` answers true for all 32 names through the WHOLE resolver — the five pure
       strings functions and the 18 math ones come from the static `ExtFunction` table, while
       tokenize/split/replace live on `CtxtFns` because they BUILD a fragment. `function-available()` takes
       its argument as a STRING (functions.c:1016 `xmlXPathStringFunction`), so the names are read from
       input.xml rather than hard-coded. * `element-available()` answers FALSE for all of them: libxslt
       registers these as FUNCTIONS only (`xsltRegisterExtModuleFunction`), never as elements, so none is an
       `ExtElement`.

       The second block calls one representative shape of every function with a
       deterministic result (`math:random` is `rand()/RAND_MAX`, math.c:460-467,
       so it is pinned by name only). The shapes follow the C's own return types:
       node-set results are counted, fragment results are copied, string results
       are printed with value-of, numbers with value-of. -->

  <xsl:variable name="a" select="/root/a"/>
  <xsl:variable name="b" select="/root/b"/>

  <xsl:template match="/">
    <xsl:for-each select="/root/names/name">
      <xsl:value-of select="concat(., ' fa=', function-available(.), ' ea=', element-available(.))"/>
      <xsl:text>&#10;</xsl:text>
    </xsl:for-each>
    <xsl:text>-- sets --&#10;</xsl:text>
    <xsl:text>difference=</xsl:text><xsl:value-of select="count(set:difference($a,$b))"/><xsl:text>&#10;</xsl:text>
    <xsl:text>intersection=</xsl:text><xsl:value-of select="count(set:intersection($a,$b))"/><xsl:text>&#10;</xsl:text>
    <xsl:text>distinct=</xsl:text><xsl:value-of select="count(set:distinct($a))"/><xsl:text>&#10;</xsl:text>
    <xsl:text>has-same-node=</xsl:text><xsl:value-of select="set:has-same-node($a,$b)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>leading=</xsl:text><xsl:value-of select="count(set:leading($a,$b))"/><xsl:text>&#10;</xsl:text>
    <xsl:text>trailing=</xsl:text><xsl:value-of select="count(set:trailing($a,$b))"/><xsl:text>&#10;</xsl:text>
    <xsl:text>-- strings --&#10;</xsl:text>
    <xsl:text>tokenize=</xsl:text><xsl:value-of select="count(str:tokenize('a,b,c', ','))"/><xsl:text>&#10;</xsl:text>
    <xsl:text>split=</xsl:text><xsl:value-of select="count(str:split('aXbXc','X'))"/><xsl:text>&#10;</xsl:text>
    <xsl:text>encode-uri=</xsl:text><xsl:value-of select="str:encode-uri('a b/c?d=e', false())"/><xsl:text>&#10;</xsl:text>
    <xsl:text>decode-uri=</xsl:text><xsl:value-of select="str:decode-uri('a%20b%2Fc%3Fd%3De', 'UTF-8')"/><xsl:text>&#10;</xsl:text>
    <xsl:text>padding=</xsl:text><xsl:value-of select="str:padding('abc', 6)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>align=</xsl:text><xsl:value-of select="str:align('ab', 'xyz')"/><xsl:text>&#10;</xsl:text>
    <xsl:text>concat=</xsl:text><xsl:value-of select="str:concat($a)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>replace=</xsl:text><xsl:copy-of select="str:replace('a, b, c', ', ', '-')"/><xsl:text>&#10;</xsl:text>
    <xsl:text>-- math --&#10;</xsl:text>
    <xsl:text>min=</xsl:text><xsl:value-of select="math:min($a)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>max=</xsl:text><xsl:value-of select="math:max($a)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>highest=</xsl:text><xsl:value-of select="count(math:highest($a))"/><xsl:text>&#10;</xsl:text>
    <xsl:text>lowest=</xsl:text><xsl:value-of select="count(math:lowest($a))"/><xsl:text>&#10;</xsl:text>
    <xsl:text>constant=</xsl:text><xsl:value-of select="math:constant('PI', 6)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>abs=</xsl:text><xsl:value-of select="math:abs(-3)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>sqrt=</xsl:text><xsl:value-of select="math:sqrt(4)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>power=</xsl:text><xsl:value-of select="math:power(2, 10)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>log=</xsl:text><xsl:value-of select="math:log(1)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>sin=</xsl:text><xsl:value-of select="math:sin(0)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>cos=</xsl:text><xsl:value-of select="math:cos(0)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>tan=</xsl:text><xsl:value-of select="math:tan(0)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>asin=</xsl:text><xsl:value-of select="math:asin(0)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>acos=</xsl:text><xsl:value-of select="math:acos(1)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>atan=</xsl:text><xsl:value-of select="math:atan(0)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>atan2=</xsl:text><xsl:value-of select="math:atan2(0, 1)"/><xsl:text>&#10;</xsl:text>
    <xsl:text>exp=</xsl:text><xsl:value-of select="math:exp(0)"/><xsl:text>&#10;</xsl:text>
  </xsl:template>

</xsl:stylesheet>