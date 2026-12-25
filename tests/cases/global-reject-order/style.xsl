<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the LOG's ORDER across two different raisers.

     `g` on line 3 is a REJECTION: `xmlParseURI` cannot consume `da ta.xml`
     whole (the space is outside `pchar`), so functions.c:296-299 logs
     `document() : failed to parse URI 'da ta.xml'` under `ctxt->inst`'s context
     line and pushes an EMPTY node-set — the global SUCCEEDS with it and the
     state only goes ERROR (xsltutils.c:770-772).

     `h` on line 4 then fails: the lookup hook logs its pair, libxml2 logs
     `XPath error : Undefined variable`, and variables.c:1166-1172 logs the
     failing-global pair and sets XSLT_STATE_STOPPED (:1173) → rc 10
     (xsltproc.c:393-394).

     xsltproc prints EVERY logged message in order, it does not pick one, so the rejection is still there —
     BEFORE `h`'s triple.

     Judge: rc 10, empty stdout, seven lines BYTE-MATCH on stderr. -->
<xsl:variable name="g" select="document('da ta.xml')"/>
<xsl:variable name="h" select="$nope"/>
<xsl:template match="/"><out>{$h}</out></xsl:template>

</xsl:stylesheet>