<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- `.//.|.` — the bare `.` alternative is current-kind like `.//.` (kinds may
     not mix), so the union stream-compiles; min_depth == 0 adds the context node
     FIRST (xpath.c:13663-13678), then the walk adds r's descendants in document
     order. -->
<xsl:template match="r">
  <out><xsl:copy-of select=".//.|."/></out>
</xsl:template>

</xsl:stylesheet>