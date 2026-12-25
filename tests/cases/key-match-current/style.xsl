<?xml version="1.0"?>
<!-- `current()` inside an xsl:key's 'match' expression answers the input DOCUMENT node, never the candidate
     the predicate walks. keys.c:686-690 sets BOTH `tctxt->node` and `xpctxt->node` to `idoc->doc` for the
     WHOLE match evaluation, and `xsltCurrentFunction` (functions.c:1073) pushes `tctxt->node`. Every sub-test
     below is a probe only the DOCUMENT node answers the way shown (the 'use' loop keeps the matched node,
     keys.c:775-776 — bug-183). -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <!-- P19: name(current()) is "" for the document node → the predicate is false
       → the key stays EMPTY (the candidate would give "val"). -->
  <xsl:key name="k1" match="val[name(current())]" use="@k"/>

  <!-- current()/@k is EMPTY for the document node (no attributes) → false →
       EMPTY. Answering the candidate would compare "one"="one" and populate it. -->
  <xsl:key name="k2" match="val[@k=current()/@k]" use="@k"/>

  <!-- current()//val is NON-EMPTY for the document node → true → the key IS
       populated. The candidate's own descendants hold no val → false → EMPTY. -->
  <xsl:key name="k3" match="val[current()//val]" use="@k"/>

  <!-- control (P19b): no current() in the match → populated. -->
  <xsl:key name="k4" match="val" use="@k"/>

  <!-- bug-183 shape: the 'use' loop's context node IS the matched node, so
       current()/@k = "one"/"two" → both entries. -->
  <xsl:key name="k5" match="val" use="current()/@k"/>

  <xsl:template match="/">
    <r>
      <a><xsl:value-of select="key('k1','one')"/></a>
      <b><xsl:value-of select="key('k2','one')"/></b>
      <c><xsl:value-of select="key('k3','one')"/></c>
      <d><xsl:value-of select="key('k4','one')"/></d>
      <e><xsl:value-of select="key('k5','one')"/></e>
      <f><xsl:value-of select="count(key('k3','one')) + count(key('k3','two'))"/></f>
      <g><xsl:value-of select="count(//val)"/></g>
    </r>
  </xsl:template>
</xsl:stylesheet>