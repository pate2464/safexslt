<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:xi="http://www.w3.org/2001/XInclude">
<xsl:template match="/"><out><xi:include href="q.xml" xpointer="xpointer(//q/@*)"><xi:fallback>FB</xi:fallback></xi:include></out></xsl:template>
</xsl:stylesheet>