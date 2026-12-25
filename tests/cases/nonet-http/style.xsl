<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- under NONET the loader refuses a matched scheme BEFORE any read (xmlIO.c:4050-4057), so the judge
       answers the refusal row `I/O error : Attempt to load network entity ...` plus the loader warning and
       the HTTP row never runs. stdout and the exit code are what the difftest locks; the two rows are
       compared exactly in the messages run. -->
  <xsl:template match="/">
    <out foo="{document('http://example.invalid/m215b3b.xml')}"/>
  </xsl:template>
</xsl:stylesheet>