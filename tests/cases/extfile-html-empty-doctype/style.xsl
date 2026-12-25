<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt" xmlns:foo="urn:foo"
    extension-element-prefixes="xt foo">
<!-- The files written here are compared with libxslt's byte for byte (see harness/difftest.py). -->

<xsl:template match="/"><out>
<xsl:document href="a.html" method="html" doctype-system="s.dtd"/>
<xsl:document href="b.html" method="html" doctype-public="-//W3C//DTD HTML 4.01//EN"/>
<xsl:document href="c.html" method="html" version="5"/>
<xsl:document href="d.html" method="html" version="4.01"/>
<xsl:document href="e.html" method="html" version="3.2"/>
<xsl:document href="f.html" method="html" version="bogus"/>
<xsl:document href="g.html" method="html" version=""/>
<xsl:document href="h.html" method="html"/>
<xsl:document href="i.html" method="html" doctype-system=""/>
<xsl:document href="j.html" method="html" doctype-public=""/>
<xsl:document href="k.html" method="foo:html" doctype-system="s.dtd"/>
<xsl:document href="l.html" method="foo:html" version="5"/>
<xsl:document href="m.html" method="foo:html"/>
<xsl:document href="n.txt" method="foo:text" doctype-system="s.dtd"/>
<xsl:document href="o.txt" method="foo:xml" doctype-system="s.dtd"/>
<xsl:document href="p.txt" method="text" doctype-system="s.dtd"/>
<xsl:document href="q.xml" method="xml" doctype-system="s.dtd"/>
<xsl:document href="r.txt" doctype-system="s.dtd"/>
<xsl:document href="s.html" method="html" version="5"><p>x</p></xsl:document>
<xsl:document href="t.html" method="html"><html><head><title>t</title></head><body><p>x</p></body></html></xsl:document>
<xsl:document href="u.html" method="foo:html" doctype-system="s.dtd"><p>x</p></xsl:document>
<xsl:document href="v.txt" method="text" doctype-system="s.dtd">abc</xsl:document>
</out></xsl:template>
</xsl:stylesheet>