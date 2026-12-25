<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- xmlBuildURI(URI, NULL) re-serialises a SCHEME-LESS reference with xmlSaveUri (uri-2.11.9.c:1947-1950),
     and the save KEEPS '/' in the path (:1248) after the parser has UNESCAPED the component (:604-612). So
     href="a%2Fb" reaches the open as "a/b": no directory "a" exists, BOTH open candidates fail and the run
     fails with "unable to save to a/b" — libxslt writes NO file. Probed both sides. Both sides fail, so
     harness/difftest.py:199 passes the case without comparing; it still pins the fix, because a regression
     would make us SUCCEED and write a file named "a%2Fb". -->
<xsl:template match="/"><out>
<xsl:document href="a%2Fb">slash kept</xsl:document>
<xsl:document href="sub%2Fout.xml">nested slash</xsl:document>
<xsl:document href="//host/p">network path</xsl:document>
<xsl:document href="a?b">query</xsl:document>
</out></xsl:template>
</xsl:stylesheet>