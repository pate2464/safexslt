<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:math="http://exslt.org/math"
  exclude-result-prefixes="math">

  <!-- pin, the LOWER half of the split — the CONTROL that keeps the shared `math_extremum` helper honest.
       `math:min` at the wrong arity logs `math:min: invalid number of arguments` through `xsltGenericError`
       and then assigns `ctxt->error` DIRECTLY (math.c:61-65), so NO `XPath error :` table line prints and the
       raise stays the PLAIN twin — the opposite of `math:max` (math.c:129-132), which shares this Rust
       helper. Both sides FAIL (rc 10), so this case is green in the score run. -->
  <xsl:template match="/">
    <out><xsl:value-of select="math:min(1, 2)"/></out>
  </xsl:template>

</xsl:stylesheet>