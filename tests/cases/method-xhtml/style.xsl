<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    xmlns:p="urn:p"
    exclude-result-prefixes="xt p"
    extension-element-prefixes="xt">
<!-- transform.c:5953-5956 is the ONE arm of the four that LOGS and CARRIES ON: a BOUND "xhtml" method prints
     "xsltApplyStylesheetInternal: unsupported method xhtml, using html", sets ctxt->type = HTML and keeps
     going, so the TRANSFORM STILL RUNS and the xt:document STILL WRITES out.xml. The run fails at the END
     because the pair only flips ctxt->state OK->ERROR (xsltutils.c:770-772) and :6171-6175 nulls the result
     on a state != OK. probe15 M2: the judge answers rc 9, EMPTY stdout and files=['out.xml']; our old
     post-transform `Err` reached the same files but logged the line AFTER the walk and without its context
     line. rc-parity guard only — difftest.py:231 does not compare files on a both-fail case;
     `an_xhtml_method_runs_the_transform_and_then_fails` is the real pin. -->
<xsl:output method="p:xhtml"/>
<xsl:template match="/">
  <out>
    <xt:document href="out.xml"><d>d</d></xt:document>
  </out>
</xsl:template>
</xsl:stylesheet>