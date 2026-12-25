<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:u="urn:u">
<xsl:output doctype-public="-//W3C//DTD XHTML 1.0 Strict//EN" doctype-system="http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd"/>
<xsl:template match="/">
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title/></head>
<body>
<a name="n1">t</a>
<b name="n2">t</b>
<p id="i" name="n3">t</p>
<div name="n4" lang="en">t</div>
<span xml:lang="fr">t</span>
<a u:name="n5" xml:lang="fr">t</a>
<input disabled="" checked="" readonly="" nowrap="x" value=""/>
<input u:disabled="" disabled=""/>
<map name="n6"/><form name="n7"/><iframe name="n8"/>
<applet name="n9"/><img name="n10" src="s"/>
</body>
</html>
</xsl:template>
</xsl:stylesheet>