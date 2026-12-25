/* Stylesheets named by an <?xml-stylesheet?> line: inside the document and in another file. */
#include "t.h"
static void go(const char *label, const char *src) {
    xmlDocPtr d = t_doc(src, "e.xml"), res; xsltStylesheetPtr st = xsltLoadStylesheetPI(d);
    printf("%s %d\n", label, st != NULL);
    if (st) { res = xsltApplyStylesheet(st, d, NULL); t_show(label, res, st); xmlFreeDoc(res); xsltFreeStylesheet(st); }
    xmlFreeDoc(d);
}
int main(void) {
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet);
    go("embedded", "<?xml-stylesheet type='text/xml' href='#st'?><!DOCTYPE d [<!ATTLIST xsl:stylesheet id ID #REQUIRED>]><d><xsl:stylesheet id='st' version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform'><xsl:template match='/'><o><xsl:value-of select='//t'/></o></xsl:template></xsl:stylesheet><t>hi</t></d>");
    t_put("pi.xsl", XSL("<xsl:template match='/'><ext/></xsl:template>"));
    go("external", "<?xml-stylesheet type='text/xsl' href='pi.xsl'?><d/>");
    go("none", "<d/>");
    return t_done();
}
