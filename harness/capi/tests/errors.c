/* Error callbacks: the host must receive the text (messages included), and failures must not free what it owns. */
#include <stdarg.h>
#include "t.h"
static void cap(void *c, const char *m, ...) { char b[2000]; va_list a; va_start(a, m); vsnprintf(b, sizeof b, m, a); va_end(a); printf("<%s>%s", (char *)c, b); }
static void run(const char *label, const char *xsl, xmlDocPtr in, int own) {
    xsltStylesheetPtr st = t_style(xsl); xsltTransformContextPtr c; xmlDocPtr res;
    if (!st) { printf("%s: no stylesheet\n", label); return; }
    c = xsltNewTransformContext(st, in); if (own) xsltSetTransformErrorFunc(c, (void *)"t", cap);
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); printf("%s: res=%d state=%d\n", label, res != NULL, c->state);
    xmlFreeDoc(res); xsltFreeTransformContext(c); xsltFreeStylesheet(st);
}
int main(void) {
    xmlDocPtr in;
    t_init(); xsltSetGenericErrorFunc((void *)"g", cap); xmlSetGenericErrorFunc((void *)"x", t_quiet);
    printf("handler %d %s\n", xsltGenericError == cap, (char *)xsltGenericErrorContext);
    in = t_doc("<r/>", "in.xml");
    run("message", XSL("<xsl:template match='/'><o><xsl:message>hello <b>x</b></xsl:message></o></xsl:template>"), in, 0);
    run("message, own handler", XSL("<xsl:template match='/'><o><xsl:message>hello</xsl:message></o></xsl:template>"), in, 1);
    run("terminate", XSL("<xsl:template match='/'><o/><xsl:message terminate='yes'>bye</xsl:message></xsl:template>"), in, 0);
    run("undefined", XSL("<xsl:template match='/'><o><xsl:value-of select='$nope'/></o></xsl:template>"), in, 1);
    run("bad pattern", XSL("<xsl:template match='a['/>"), in, 0);
    run("not a stylesheet", "<notxsl/>", in, 0);
    printf("NULL args %d %d\n", xsltApplyStylesheet(NULL, in, NULL) == NULL, xsltParseStylesheetDoc(NULL) == NULL);
    xmlFreeDoc(in); xsltSetGenericErrorFunc(NULL, NULL);
    return t_done();
}
