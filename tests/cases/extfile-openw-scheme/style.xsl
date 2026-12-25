<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the OUTPUT open is `xmlFileOpenW`, NOT 2.16's `xmlConvertUriToPath` — 2.11.9 has no such function. It
     knows only TWO case-insensitive prefixes, `file://localhost/` (17 bytes) and `file:///` (8), and on
     _WIN32 the remainder starts AFTER the whole prefix, so href="file:///o.txt" writes "o.txt". Every shape
     here SUCCEEDS on both sides, so the case compares the files instead of passing as "both fail". -->
<xsl:template match="/"><out>
<xsl:document href="file:///w1.txt">three slashes</xsl:document>
<xsl:document href="file://localhost/w2.txt">localhost</xsl:document>
<xsl:document href="FILE:///w3.txt">upper case</xsl:document>
<xsl:document href="file:///w4%2Etxt">escaped dot</xsl:document>
</out></xsl:template>
</xsl:stylesheet>