<!-- libxml2's RECOVERY: ONE document, SEVERAL `parser error :` blocks.

     `xmlFatalErrMsg` only sets `wellFormed = 0` (error.c); `xmlParseEndTag2`
     returns and `xmlParseContentInternal`'s loop (parser.c:9852-9916) keeps
     going, so the NEXT end tag is compared against the NEXT open element and
     raises its own block. `<r><a></b></c></r>` therefore answers THREE:

       style.xsl:1: parser error : Opening and ending tag mismatch: a line 1 and b
       <r><a></b></c></r>
                 ^
       style.xsl:1: parser error : Opening and ending tag mismatch: r line 1 and c
       <r><a></b></c></r>
                     ^
       style.xsl:1: parser error : Extra content at the end of the document
       <r><a></b></c></r>
                     ^

     The third block is the document level's `xmlParserCheckEOF`: after the recovery `</r>` is still
     unconsumed.

     rc 4 on both sides, so the difftest is vacuous - the block is stderr-only. -->
<r><a></b></c></r>