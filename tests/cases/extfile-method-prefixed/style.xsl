<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:foo="urn:foo">
<!-- The files written here are compared with libxslt's byte for byte (see harness/difftest.py). -->
<!-- @method is split at its first ':' by xsltGetQNameURI (xsltutils.c:837-893). An UNBOUND prefix leaves
     style->method NULL, so the element serializes as XML and succeeds; a BOUND prefix (or the "xml:"
     shortcut) leaves style->methodURI set, which the save refuses (xsltutils.c:1578-1584) — and
     xsltSaveResultToFilename discards that error (:1766) after the file was created (:1758), so an EMPTY file
     and SUCCESS. -->

<xsl:template match="/"><out>
<xsl:document href="m-plain.html" method="html"><html><head><title>p</title></head></html></xsl:document>
<xsl:document href="m-unbound.html" method="bar:html"><d>unbound</d></xsl:document>
<xsl:document href="m-foo-html.html" method="foo:html"><html><head><title>t</title></head></html></xsl:document>
<xsl:document href="m-xml-html.html" method="xml:html"><html><head><title>x</title></head></html></xsl:document>
</out></xsl:template>
</xsl:stylesheet>