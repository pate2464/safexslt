<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- A uri `xmlParseURI` rejects (a space) does NOT stop the walk: functions.c:297-302 pushes an empty
     node-set and `goto error` without setting ctxt->error, so the SECOND document() still reaches the
     resolver and its failed LOAD is what the oracle reports. Our side used to stop at the parse error and
     name that instead. -->
<xsl:copy-of select="concat(document('da ta.xml'), document('no-such-file.xml'))"/>
</out>
</xsl:template>
</xsl:stylesheet>