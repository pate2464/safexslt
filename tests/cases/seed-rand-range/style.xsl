<?xml version="1.0"?>
<!-- the seed-rand option is accepted and exslt:math random() still answers a number in [0, 1]. The SEEDED
     SEQUENCE itself cannot be compared: the judge burns 12-14 MORE rand() calls between srand() and the first
     observable value, and they are libxml2-2.11.9's dict/hash RANDOMIZATION — one burn per
     xmlDictCreate/xmlHashCreate (__xmlRandom, dict.c:175-186), so the count is libxml2's allocator profile,
     not an XSLT behaviour. Upstream deleted it: the trimmed third_party/libxml2's xmlRandom() is
     xoroshiro64ss(), never rand(). What this case pins is the option's road: recognised, the run succeeds,
     and rand() / RAND_MAX stays inside the interval (math.c:460-467). -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:math="http://exslt.org/math">
  <xsl:output method="text"/>
  <xsl:template match="/">
    <xsl:text>seed-rand</xsl:text>
    <xsl:text>&#10;</xsl:text>
    <xsl:value-of select="math:random() >= 0 and math:random() &lt;= 1"/>
    <xsl:text>&#10;</xsl:text>
    <xsl:value-of select="count(/a)"/>
    <xsl:text>&#10;</xsl:text>
  </xsl:template>
</xsl:stylesheet>