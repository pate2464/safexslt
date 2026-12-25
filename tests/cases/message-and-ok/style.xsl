<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- POSITIVE control: globals run, the template writes an `xsl:message` and nothing fails. Both sides must
       SUCCEED with identical bytes — this is what catches an over-eager "the last logged event wins" rule
       turning a successful transform into a failure (a both-fail case cannot). -->
  <xsl:variable name="g0" select="'a'"/>
  <xsl:template match="/">
    <out><xsl:message>MSG</xsl:message><xsl:value-of select="$g0"/></out>
  </xsl:template>
</xsl:stylesheet>