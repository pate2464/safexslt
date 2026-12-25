<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- EUC-JP output: both judges transcode it; the bytes are identical over
       the whole valid-XML BMP EXCEPT the C1 controls, which split by platform
       (probed): the Linux judge emits U+0080..=U+008D and U+0090..=U+009F as
       single bytes, the difftest's Windows oracle char-refs every one of
       U+0080..=U+009F (U+008E/U+008F/U+00A0 char-ref on both). The text pins
       the single-byte rules (identity runs around the two lead bytes, the
       YEN SIGN and OVERLINE sharing their JIS X 0201 byte with the backslash
       and tilde, CR escaped by the serializer), the halfwidth katakana, both
       grid roads (X 0208 and X 0212-only) and the decimal char-refs for
       everything else. -->
  <xsl:output method="xml" encoding="EUC-JP" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>