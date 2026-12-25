<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    xmlns:p="urn:p"
    exclude-result-prefixes="xt p"
    extension-element-prefixes="xt">
<!-- transform.c:3722-3726: a BOUND prefix whose local part is not xml/html/text/xhtml LOGS "xsltDocumentElem:
     unsupported method (%s)" and `goto error` (:3850-3863, a plain return). The pair raises the state
     OK->ERROR only (xsltutils.c:770-772), so THIS element writes NO file (it leaves before the content run at
     :3745) but the WALK GOES ON and the LATER xt:document STILL WRITES out.xml. The judge answers rc 9, EMPTY
     stdout and files=['out.xml']; our old immediate `Err` unwind wrote NOTHING and dropped the context line.
     B2 pins the children: a write INSIDE the failing element never runs, only out2.xml after it does.
     rc-parity guard only — difftest.py:231 does not compare files on a both-fail case. -->
<xsl:template match="/">
  <out>
    <xt:document href="bad.xml" method="p:bar">
      <xt:document href="inner.xml"><d>i</d></xt:document>
    </xt:document>
    <xt:document href="out.xml"><d>d</d></xt:document>
  </out>
</xsl:template>
</xsl:stylesheet>