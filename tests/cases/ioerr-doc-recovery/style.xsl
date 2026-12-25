<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the RECOVERY shape on the DOCUMENT-ELEMENT road. The URI-unescaped candidate "a&lt;b.xml" cannot be
     created on Windows (ERROR_INVALID_NAME to EINVAL), so the raw "a%3Cb.xml" opens and the run SUCCEEDS, but
     libxml2 raised the failed attempt's line at the attempt's moment (xmlFileOpenW to xmlIOErr, 2.11.9
     xmlIO.c:920), so the judge answers `I/O error : Invalid argument` on stderr with exit 0. -->
<xsl:template match="/"><out><xsl:document href="a%3Cb.xml">recovery</xsl:document></out></xsl:template>
</xsl:stylesheet>