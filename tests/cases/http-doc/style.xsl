<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- an `http://` document() that the judge cannot fetch. stdout and the exit code are what the difftest
       locks; the judge stderr for this URI is `error : No such file or directory` plus the loader row
       `warning: failed to load external entity ...` (probe3.py / probe4.py), compared exactly only in the
       messages run. -->
  <xsl:template match="/">
    <out foo="{document('http://example.invalid/m215b3.xml')}"/>
  </xsl:template>
</xsl:stylesheet>