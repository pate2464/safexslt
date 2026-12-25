<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:math="http://exslt.org/math"
  exclude-result-prefixes="math">

  <!-- the math module's four NODE-SET functions (math.c:29-46 min, :98-115 max, :165-196 highest, :245-276
       lowest). min/max answer NAN on an empty set or when ANY node casts to NAN; highest/lowest answer an
       EMPTY node-set there, and collect EVERY node at the extreme — xmlXPathNodeSetAddUnique APPENDS
       (xpath.c:2845), so the two 9s both survive highest(). -->
  <xsl:template match="/">
    <out>
      avail-min:  <xsl:value-of select="function-available('math:min')"/>
      avail-max:  <xsl:value-of select="function-available('math:max')"/>
      avail-high: <xsl:value-of select="function-available('math:highest')"/>
      avail-low:  <xsl:value-of select="function-available('math:lowest')"/>
      min:        <xsl:value-of select="math:min(//v)"/>
      max:        <xsl:value-of select="math:max(//v)"/>
      min-empty:  <xsl:value-of select="math:min(//nope)"/>
      max-empty:  <xsl:value-of select="math:max(//nope)"/>
      high-count: <xsl:value-of select="count(math:highest(//v))"/>
      high-vals:  <xsl:for-each select="math:highest(//v)"><xsl:value-of select=".""/>.</xsl:for-each>
      low-count:  <xsl:value-of select="count(math:lowest(//v))"/>
      low-vals:   <xsl:for-each select="math:lowest(//v)"><xsl:value-of select=".""/>.</xsl:for-each>
      high-nan:   <xsl:value-of select="count(math:highest(//bad))"/>
      low-nan:    <xsl:value-of select="count(math:lowest(//bad))"/>
      min-nan:    <xsl:value-of select="math:min(//bad)"/>
    </out>
  </xsl:template>

</xsl:stylesheet>