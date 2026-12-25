<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:import href="file:///my%20dir/inc.xsl"/>
<xsl:template match="/"><out><xsl:call-template name="imp"/></out></xsl:template>
</xsl:stylesheet>