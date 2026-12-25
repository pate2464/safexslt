<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- diagnosis: bug-200's shape with a BOGUS name inside the pattern predicate. If the oracle still prints
     "found", the predicate does not decide the match; if it prints nothing, element-available decides. -->
<xsl:template match="*[element-available('bogus')]">
  <text>found</text>
</xsl:template>

</xsl:stylesheet>