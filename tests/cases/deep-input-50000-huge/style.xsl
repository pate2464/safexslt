<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- Elements 50,000 levels deep: reading, stripping and searching work at any depth. -->
<xsl:strip-space elements="*"/>
<xsl:key name="k" match="a" use="@i"/>
<xsl:template match="/">
<o all="{count(//a)}" length="{string-length(.)}" keyed="{count(key('k','1'))}" above="{count(//a[not(a)]/ancestor::*)}"/>
</xsl:template>
</xsl:stylesheet>
