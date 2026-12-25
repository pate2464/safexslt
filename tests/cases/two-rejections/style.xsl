<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- Two uris `xmlParseURI` rejects: the oracle's message comes from `_error_log.last_error`, the LAST message
     xsltTransformError logged, so it names the SECOND uri. Our record must be overwritten on every rejection,
     not kept at the first. -->
<xsl:copy-of select="concat(document('da ta.xml'), document('da ub.xml'))"/>
</out>
</xsl:template>
</xsl:stylesheet>