<!-- libxml2's `Opening and ending tag mismatch` block on the STYLESHEET road.

     parser.c:9440-9451 closes an element with `xmlParseNameAndCompare` /
     `xmlParseQNameAndCompare` against `ctxt->name` (the name the start tag
     pushed) and raises XML_ERR_NAME_REQUIRED's message
     `Opening and ending tag mismatch: %s line %d and %s`. Its three arguments
     are `ctxt->name` = the start tag's LOCAL name (`a`), `tag->line` = the line
     the start tag's `<` sat on (1, captured at parser.c:9769 BEFORE the tag is
     read), and whatever the compare returned - the RAW Nmtoken when the start
     tag had no prefix (`b` here), the LOCAL name when it did, or `unparsable`.

     The raise is AFTER `NEXT1`, so `cur` is one past `</b>`'s `>` (column 10)
     and the block's own line is counted there too:

       style.xsl:1: parser error : Opening and ending tag mismatch: a line 1 and b
       <r><a></b></r>
                 ^

     Judge: rc 4 on both sides, so the difftest is vacuous - the block is stderr-only. -->
<r><a></b></r>