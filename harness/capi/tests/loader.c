/* xsltSetLoaderFunc: lxml, WebKit and others load every document() and import through this. */
#include "t.h"
static xmlDocPtr load(const xmlChar *uri, xmlDictPtr dict, int opt, void *c, xsltLoadType t) {
    const char *s = NULL; (void)dict; (void)c;
    printf("load %s type=%d opt=%d\n", t_s(uri), t, opt);
    if (strstr((char *)uri, "imp.xsl")) s = XSL("<xsl:template match='d'><imported><xsl:value-of select='.'/></imported></xsl:template>");
    if (strstr((char *)uri, "data.xml")) s = "<d>from loader</d>";
    return s ? xmlReadMemory(s, (int)strlen(s), (char *)uri, NULL, opt) : NULL;
}
int main(void) {
    xsltStylesheetPtr st; xmlDocPtr in, res;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet); xmlSetGenericErrorFunc(NULL, t_quiet); xsltSetLoaderFunc(load);
    st = t_style(XSL("<xsl:import href='mem/imp.xsl'/><xsl:template match='/'><o><xsl:apply-templates select='document(\"data.xml\")/d'/><again><xsl:value-of select='document(\"data.xml\")'/></again><none><xsl:value-of select='count(document(\"gone.xml\"))'/></none></o></xsl:template>"));
    in = t_doc("<r/>", "dir/in.xml"); res = xsltApplyStylesheet(st, in, NULL); t_show("loader", res, st);
    xmlFreeDoc(res); xmlFreeDoc(in); xsltFreeStylesheet(st); xsltSetLoaderFunc(NULL);
    st = t_style(XSL("<xsl:import href='mem/imp.xsl'/>")); printf("import without loader: %d\n", st != NULL); xsltFreeStylesheet(st);
    return t_done();
}
