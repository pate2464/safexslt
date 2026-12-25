<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:math="http://exslt.org/math"
  exclude-result-prefixes="math">

  <!-- the math module's fourteen SCALAR functions (math.c). Every one pops its arguments with
       xmlXPathPopNumber/PopString (xpath.c:2074/:2099), answers NAN when an argument is NAN, else the libm
       call. `random` is nondeterministic and stays out of the corpus (xalan math15 is skipped). -->
  <xsl:template match="/">
    <out>
      avail-abs:    <xsl:value-of select="function-available('math:abs')"/>
      avail-sqrt:   <xsl:value-of select="function-available('math:sqrt')"/>
      avail-power:  <xsl:value-of select="function-available('math:power')"/>
      avail-log:    <xsl:value-of select="function-available('math:log')"/>
      avail-const:  <xsl:value-of select="function-available('math:constant')"/>
      avail-atan2:  <xsl:value-of select="function-available('math:atan2')"/>
      abs-neg:      <xsl:value-of select="math:abs(-5)"/>
      abs-pos:      <xsl:value-of select="math:abs(5)"/>
      abs-node:     <xsl:value-of select="math:abs(//v)"/>
      abs-str-bad:  <xsl:value-of select="math:abs('abc')"/>
      abs-bool:     <xsl:value-of select="math:abs(true)"/>
      sqrt-4:       <xsl:value-of select="math:sqrt(4)"/>
      sqrt-2:       <xsl:value-of select="math:sqrt(2)"/>
      sqrt-neg:     <xsl:value-of select="math:sqrt(-1)"/>
      power-2-10:   <xsl:value-of select="math:power(2,10)"/>
      power-25-25:  <xsl:value-of select="math:power(2.5,2.5)"/>
      power-neg:    <xsl:value-of select="math:power(-10,2.5)"/>
      log-1:        <xsl:value-of select="math:log(1)"/>
      log-neg:      <xsl:value-of select="math:log(-1)"/>
      sin-0:        <xsl:value-of select="math:sin(0)"/>
      sin-1:        <xsl:value-of select="math:sin(1)"/>
      cos-0:        <xsl:value-of select="math:cos(0)"/>
      cos-1:        <xsl:value-of select="math:cos(1)"/>
      tan-0:        <xsl:value-of select="math:tan(0)"/>
      tan-1:        <xsl:value-of select="math:tan(1)"/>
      asin-0:       <xsl:value-of select="math:asin(0)"/>
      asin-1:       <xsl:value-of select="math:asin(1)"/>
      asin-bad:     <xsl:value-of select="math:asin(2)"/>
      acos-1:       <xsl:value-of select="math:acos(1)"/>
      acos-0:       <xsl:value-of select="math:acos(0)"/>
      atan-0:       <xsl:value-of select="math:atan(0)"/>
      atan-1:       <xsl:value-of select="math:atan(1)"/>
      atan2-11:     <xsl:value-of select="math:atan2(1,1)"/>
      atan2-10:     <xsl:value-of select="math:atan2(1,0)"/>
      atan2-01:     <xsl:value-of select="math:atan2(0,1)"/>
      atan2-neg:    <xsl:value-of select="math:atan2(-1,-1)"/>
      exp-0:        <xsl:value-of select="math:exp(0)"/>
      exp-1:        <xsl:value-of select="math:exp(1)"/>
      const-PI-1:   <xsl:value-of select="math:constant('PI',1)"/>
      const-PI-10:  <xsl:value-of select="math:constant('PI',10)"/>
      const-PI-all: <xsl:value-of select="math:constant('PI',52)"/>
      const-E-3:    <xsl:value-of select="math:constant('E',3)"/>
      const-LN2-5:  <xsl:value-of select="math:constant('LN2',5)"/>
      const-SQ2-3:  <xsl:value-of select="math:constant('SQRRT2',3)"/>
      const-bad:    <xsl:value-of select="math:constant('NOPE',3)"/>
      const-zero:   <xsl:value-of select="math:constant('PI',0)"/>
      const-node:   <xsl:value-of select="math:constant(//name,10)"/>
    </out>
  </xsl:template>

</xsl:stylesheet>