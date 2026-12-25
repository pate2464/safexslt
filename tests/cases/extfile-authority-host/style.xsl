<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- a scheme-less "//" href computes "//host/p" (xmlSaveUri re-emits the parsed server verbatim,
     uri-2.11.9.c:1166-1176). xsltCheckWrite then parses THAT (security.c:358): the authority "host" is a
     separate component, so uri->path is "/p" and the scan's directory is the drive root, which EXISTS —
     nothing is created and the element proceeds to the open, which fails on the UNC name: the oracle answers
     rc 9 + two "I/O error" lines + "unable to save to //host/p". The old write_target handed the WHOLE
     "//host/p" to create_dir_chain, whose mkdir of the drive-root "host" fails → ret < 0 → the SILENT SKIP at
     transform.c:3491 → rc 0 and no file. Both sides fail here, which difftest.py:231 accepts; the case still
     pins the fix, because a regression would make us succeed (rc 0). -->
  <xsl:template match="/">
    <out><xsl:document href="//host/p">b</xsl:document></out>
  </xsl:template>
</xsl:stylesheet>