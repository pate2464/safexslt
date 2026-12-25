<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the output open URI-unescapes a scheme-less name before it opens it (xmlIO-2.11.9.c:2638-2650) and falls
     back to the raw name when that open fails (:2696-2727). Every file below is compared byte for byte with
     libxslt by harness/difftest.py. -->
<xsl:template match="/"><out>
<xsl:document href=" -">leading space</xsl:document>
<xsl:document href="pct%20x.xml">pct space</xsl:document>
<xsl:document href="with space.xml">literal space</xsl:document>
<xsl:document href="a%3Cb.xml">escaped lt, unopenable</xsl:document>
<xsl:document href="%252D.txt">double escaped, not the dash</xsl:document>
</out></xsl:template>
</xsl:stylesheet>