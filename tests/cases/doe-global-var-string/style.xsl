<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- Probe P20: a global variable's RTF body marks its xsl:text, but the
     string-value cast ignores the marker — a plain value-of escapes it. -->
<xsl:variable name="v"><xsl:text disable-output-escaping="yes">&lt;</xsl:text></xsl:variable>
<xsl:template match="/">
  <out><xsl:value-of select="$v"/></out>
</xsl:template>

</xsl:stylesheet>