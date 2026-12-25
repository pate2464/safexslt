<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the mkdir walk and the open do NOT see the same name. options.json runs `-o "dir%2Fout.xml"`:
     xsltCheckWritePath (security.c:289-338) walks the CANONICALISED name, whose path component is
     "dir%2Fout.xml" — one piece, so NO directory is created (:359-367 keeps the whole string when the
     reference carries no scheme). The open then tries the UNESCAPED "dir/out.xml" (:2659-2690), which fails
     because "dir" does not exist, and falls back to the raw name (:2696-2727) — so the file is
     "dir%2Fout.xml". Both sides succeed and the difftest compares the name it wrote. -->
  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
</xsl:stylesheet>