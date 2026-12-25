<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the parser UNESCAPES every component BEFORE the merge (uri-2.11.9.c:604-612), so a "%2F" in the @href is
     a real '/' there — and "%2Fabs" therefore parses to the path "/abs", which step 5
     (uri-2.11.9.c:2060-2066) takes as an ABSOLUTE path. Step 7 saves it as "/abs", the root of the current
     drive, which cannot be opened: the oracle FAILS (rc 11, "I/O error : Permission denied") and writes NO
     file. The old merge kept "%2Fabs" VERBATIM, whose RAW candidate is a legal name — so we SUCCEEDED and
     left "%2Fabs" behind. Both sides fail here, which difftest.py:229 accepts; the case still pins the fix,
     because a regression would make us succeed. options.json runs `-o out.xml`. -->
  <xsl:template match="/">
    <out><xsl:document href="%2Fabs">body</xsl:document></out>
  </xsl:template>
</xsl:stylesheet>