<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- the `documents/message` shape — a normal message then a terminating one. libxslt prints the content
       through the error handler (xsltutils.c:522), sets XSLT_STATE_STOPPED (:527-528), nulls the result
       (transform.c:6173) and xsltproc exits 10 after `no result for %s` (xsltproc.c:393-394, :403-405). Both
       sides must FAIL; the stderr shape (content printed exactly once, then `no result for`) is locked by the
       unit tests, not by the difftest (it ignores stderr on failure). -->
  <xsl:template match="/">
    <xsl:message>A simple message</xsl:message>
    <xsl:message terminate="yes">A fatal message</xsl:message>
  </xsl:template>
</xsl:stylesheet>