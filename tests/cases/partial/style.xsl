<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the PARTIAL AVT. attrvt.c:390-399 SKIPS a NULL expression chunk (`if (tmp != NULL)`) and the loop CARRIES
     ON, so `xsltEvalAVT`'s `ret` is NON-NULL as soon as the literal "a" landed: templates.c:828-830 assigns
     it and logs NOTHING at the site. Only the state is STOPPED (templates.c:166), so the result is nulled
     (transform.c:6173) and xsltproc exits 10 — with no "Failed to evaluate the AVT" line, unlike the
     `{$nope}`-only shape. BOTH sides fail here (the judge prints the undefined-variable error instead), so
     this case is vacuous on the score run; it pins that we do NOT succeed and that the partial shape stays
     STOPPED (rc 10), not ERROR (rc 9). -->
<xsl:template match="/">
  <out foo="a{$nope}">x</out>
</xsl:template>

</xsl:stylesheet>