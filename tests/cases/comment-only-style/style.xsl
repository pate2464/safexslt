<!-- libxml2's `parser error :` block on a stylesheet with NO root element.

     `xmlParseDocument` runs the prolog Misc and then `GROW; if (RAW != '<')`
     (parser.c:10501-10505) raises XML_ERR_DOCUMENT_EMPTY with the message
     "Start tag expected, '<' not found". Its generic-error handler prints THREE
     rows BEFORE xsltproc.c:837-840's `cannot parse %s` + 4:

       style.xsl:2: parser error : Start tag expected, '<' not found
       <the empty source line>
       ^

     `cur` is at EOF (offset 12), which IS the buffer's NUL terminator, so the
     80-char window is EMPTY and the caret sits at column 0
     (`runtime::parser_warning_context`, error.c:360-393). The line is 2 because
     libxml2 starts every input at 1 and bumps it on each LF consumed.

     Judge: rc 4 on both sides, so the difftest is vacuous — the block is stderr-only. -->