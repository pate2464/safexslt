<?xml version="1.0"?>
<!-- The MARK decides whether the element's attributes are AVT-compiled:
     xslt.c:5022-5029 sends a MARKED element down the precompute branch, whose
     attributes are never compiled, while xslt.c:5030-5047 compiles every OTHER
     element's attributes. The template is ABOVE the include, so `ex` is not a
     token yet: `ex:a` is a literal result element and @foo IS a template —
     the answer is foo="X" (the string-value of <b/> is empty). -->
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:ex="http://example.org/ext">

  <xsl:template match="b">
    <out><ex:a foo="X{.}"/></out>
  </xsl:template>

  <xsl:include href="inc.xsl"/>

</xsl:stylesheet>