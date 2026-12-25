/* Every way to load a stylesheet from a file and to save a result. */
#include "t.h"
#ifdef _WIN32
#define fileno _fileno
#endif
int main(void) {
    xsltStylesheetPtr st; xmlDocPtr in, res; FILE *h; xmlOutputBufferPtr b;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet);
    t_put("f.xsl", XSL("<xsl:include href='g.xsl'/><xsl:output encoding='ISO-8859-1' indent='yes'/><xsl:template match='/'><o><xsl:call-template name='g'/></o></xsl:template>"));
    t_put("g.xsl", XSL("<xsl:template name='g'><g>&#233;&#8364;</g></xsl:template>"));
    st = xsltParseStylesheetFile(BAD_CAST "f.xsl");
    printf("missing file: %d\n", xsltParseStylesheetFile(BAD_CAST "nope.xsl") == NULL);
    in = t_doc("<r/>", "in.xml"); res = xsltApplyStylesheet(st, in, NULL);
    printf("filename %d\n", xsltSaveResultToFilename("o1.xml", res, st, 0)); t_cat("o1.xml");
    h = fopen("o2.xml", "wb"); printf("file %d\n", xsltSaveResultToFile(h, res, st)); fclose(h); t_cat("o2.xml");
    b = xmlOutputBufferCreateFilename("o3.xml", NULL, 0); printf("buf %d\n", xsltSaveResultTo(b, res, st)); xmlOutputBufferClose(b); t_cat("o3.xml");
    h = fopen("o4.xml", "wb"); printf("fd %d\n", xsltSaveResultToFd(fileno(h), res, st)); fclose(h); t_cat("o4.xml");
    printf("bad dir %d\n", xsltSaveResultToFilename("no/such/dir/o.xml", res, st, 0));
    xmlFreeDoc(res);
    printf("run %d\n", xsltRunStylesheet(st, in, NULL, "o5.xml", NULL, NULL)); t_cat("o5.xml");
    xmlFreeDoc(in); xsltFreeStylesheet(st);
    return t_done();
}
