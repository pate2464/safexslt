<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a TWO-LEVEL xml:base chain whose OUTER base is scheme-bearing. xmlNodeGetBase walks UP (tree.c:5023),
       so `<s xml:base='sub/'>` is resolved against `<r xml:base='urn:x'>` — the scheme survives (the oracle
       builds `urn:sub/data.xml`) — and tree.c:5053-5056 then stops the walk at the `urn:` prefix, skipping
       the document-URL fallback. We used to lose the scheme and load the local sub/data.xml (printed SUB), so
       the two sides disagreed: empty vs "SUB". -->
  <xsl:template match="/">
    <r xml:base="urn:x">
      <s xml:base="sub/">
        <xsl:value-of select="string(document('data.xml'))"/>
      </s>
    </r>
  </xsl:template>
</xsl:stylesheet>