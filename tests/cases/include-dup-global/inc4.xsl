<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- shape trip: sits BETWEEN the principal's two `trip` declarations -> the
       principal's LAST one (T2) still wins. -->
  <xsl:param name="trip" select="'TRIP_INC'"/>
</xsl:stylesheet>