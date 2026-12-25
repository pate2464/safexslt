<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- The files written here are compared with libxslt's byte for byte (see harness/difftest.py). -->
<!-- transform.c:3503-3507 sets ctxt->outputFile to the OUTER element's filename for its content run, so the
     INNER @href resolves against the outer's DIRECTORY, not the cwd. The inner file therefore lands in sub/,
     next to the outer one. -->

<xsl:template match="/"><out><xsl:document href="sub/o.xml">out<xsl:document href="i.xml">inner</xsl:document></xsl:document></out></xsl:template>
</xsl:stylesheet>