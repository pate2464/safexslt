<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the NAME-TEST road's `XPath error : Undefined namespace prefix`.

     A prefixed node test (`q:a`) whose prefix is not bound reaches libxml2's `xmlXPathNodeCollectAndTest`
     (xpath.c:12010-12015), which raises `XP_ERROR0(XPATH_UNDEF_PREFIX_ERROR)` -> `xmlXPathErr` (:705). The
     message table (:624) is the FIXED string "Undefined namespace prefix\n" — no prefix name — so libxml2
     prints that line as a BARE log entry. The evaluator unwinds at the first Err, so the line is logged once
     per evaluation; `xsl:sort`'s per-node key loop (xsltutils.c:1075-1139) does not unwind, so it logs once
     per node.

     This is the for-each road: both sides FAIL (rc 10, empty stdout), so the
     difftest is vacuous on stdout. The engine line itself is pinned by the unit
     tests in crates/safexslt/src/runtime.rs. -->
<xsl:template match="/">
  <xsl:for-each select="q:a"><o/></xsl:for-each>
</xsl:template>

</xsl:stylesheet>