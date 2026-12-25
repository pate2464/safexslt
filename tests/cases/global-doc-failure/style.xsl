<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a `document()` that fails inside a GLOBAL is recorded, and a LATER global that errors makes the run
       fail. The oracle still reports the recorded uri (its exception slot lives on the resolver context and
       is raised AHEAD of the transform's own error), while our engine used to drop the context — and the
       recorded uri — with the `Err`. `missing.xml` does not exist, so BOTH sides fail; this case locks that
       the transform keeps failing (it must never start succeeding) and that the failure is recorded during
       the global phase at all. The uri itself is unscored — difftest ignores stderr when both sides fail — so
       the discrimination lives in the unit test a_failed_document_in_a_global_survives_a_later_global_error. -->
  <xsl:variable name="a" select="document('missing.xml')"/>
  <xsl:variable name="b" select="document()"/>
  <xsl:template match="/">
    <out><xsl:value-of select="$b"/></out>
  </xsl:template>
</xsl:stylesheet>