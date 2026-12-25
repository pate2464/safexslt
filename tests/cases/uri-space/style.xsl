<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- functions.c:296-302 runs xmlParseURI on the RAW document() uri and a NULL return is a TRANSFORM error,
       `document() : failed to parse URI '<uri>'`. A space is not a pchar (uri-2.11.9.c:198-200), so neither
       the absolute nor the relative production consumes `da ta.xml` whole and the oracle FAILS. We used to
       accept any characters and try to LOAD the file, reporting `Cannot resolve URI` instead. Both sides fail
       here, so the case locks that the transform never starts succeeding; the message itself is unscored
       (difftest ignores stderr on a both-fail) and lives in the unit test
       a_document_uri_with_a_space_fails_the_transform. -->
  <xsl:template match="/">
    <out><xsl:value-of select="document('da ta.xml')"/></out>
  </xsl:template>
</xsl:stylesheet>