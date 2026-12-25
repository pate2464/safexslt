<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the WALK-TIME order: a message and a log entry interleave the way libxslt's handler saw them.

     `g0` on line 3 is a REJECTION: `xmlParseURI` cannot consume `da ta.xml` whole
     (the space is outside `pchar`), so functions.c:296-299 raises it through
     `xsltTransformError`, whose handler runs AT ONCE — xsltutils.c:780-781 prints
     the `runtime error:` context line and then the message, immediately.

     The template on line 4 then writes `<xsl:message>MSG1</xsl:message>`, which
     goes through the SAME handler (xsltutils.c:522-524) at its own instruction.

     So the judge answers the rejection pair FIRST and `MSG1` SECOND.

     Judge: rc 9, empty stdout, three lines BYTE-MATCH on stderr (`-messages`). -->
<xsl:variable name="g0" select="document('da ta1.xml')"/>
<xsl:template match="/"><out><xsl:message>MSG1</xsl:message></out></xsl:template>

</xsl:stylesheet>