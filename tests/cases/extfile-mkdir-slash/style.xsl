<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- xmlSaveUri UNESCAPES "%2F" into '/', so the filename carries a separator. xsltCheckWrite then CREATES
     that directory (security.c:328-330) and the open succeeds — the run used to FAIL here. -->
<xsl:template match="/"><out><xsl:document href="a%2Fb.xml"><r/></xsl:document>
<xsl:document href="c%2Fd%2Fe.xml"><s/></xsl:document></out></xsl:template>
</xsl:stylesheet>