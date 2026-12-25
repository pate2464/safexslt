/* The error functions called BY the host: the default handlers, xsltPrintErrorContext and xsltTransformError. */
#include <stdarg.h>
#include "t.h"
#define OUT "error_calls.tmp"
static void cap(void *c, const char *m, ...) { char b[2000]; va_list a; va_start(a, m); vsnprintf(b, sizeof b, m, a); va_end(a); printf("<%s>%s", (char *)c, b); }
static xmlNodePtr find(xmlNodePtr n, const char *name) {
    for (; n; n = n->next) { xmlNodePtr r; if (n->name && !strcmp((const char *)n->name, name)) return n; if ((r = find(n->children, name))) return r; }
    return NULL;
}
static void fn_bad(xmlXPathParserContextPtr c, int n) {
    xsltTransformContextPtr t = xsltXPathGetTransformContext(c); (void)n;
    xsltTransformError(t, NULL, t->inst, "bad %s, %d%%\n", "thing", 42); printf("state %d\n", t->state);
    xmlXPathReturnString(c, xmlStrdup(BAD_CAST "v"));
}
static void run(const char *label, xsltStylesheetPtr st, xmlDocPtr in, int own) {
    xsltTransformContextPtr c = xsltNewTransformContext(st, in); xmlDocPtr res;
    if (own) xsltSetTransformErrorFunc(c, (void *)"t", cap);
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); printf("%s: res=%d state=%d\n", label, res != NULL, c->state);
    if (res) xmlFreeDoc(res); xsltFreeTransformContext(c);
}
int main(void) {
    xmlDocPtr in, nourl; xsltStylesheetPtr st; xsltTransformContextPtr c; FILE *f; xmlNodePtr n; long big = 1234567890L;
    t_init(); xmlSetGenericErrorFunc(NULL, t_quiet);
    printf("set %d %d %d %d\n", xsltGenericError != NULL, xsltGenericDebug != NULL, xsltGenericErrorContext == NULL, xsltGenericDebugContext == NULL);
    xsltGenericDebug(xsltGenericDebugContext, "nothing listens\n");
    /* Stylesheets are compiled while nobody listens to the debug lines: they depend on how the real library was built. */
    st = t_style(XSL("<xsl:template match='/'><o><xsl:message>to the file</xsl:message></o></xsl:template>")); in = t_doc("<r><a x='1'/>\n<b/></r>", "in.xml");
    /* A file as the context, no handler: the default ones write there. */
    f = fopen(OUT, "wb"); xsltSetGenericErrorFunc(f, NULL); xsltSetGenericDebugFunc(f, NULL);
    xsltGenericError(xsltGenericErrorContext, "plain\n");
    xsltGenericError(xsltGenericErrorContext, "s[%s] [%8s] [%-8s] [%.2s] [%*s] c[%c] %%\n", "abc", "abc", "abc", "abc", 5, "ab", 'x');
    xsltGenericError(xsltGenericErrorContext, "d[%d] [%i] [%5d] [%-5d] [%05d] [%+d] [% d] [%.3d] u[%u] x[%x] [%X] [%#x] o[%o]\n", -7, 7, 42, 42, -42, 42, 42, 7, 4000000000u, 255u, 255u, 255u, 8u);
    xsltGenericError(xsltGenericErrorContext, "l[%ld] [%lu] ll[%lld] h[%hd] hh[%hhd] z[%zu]\n", big, (unsigned long)big, 1234567890123456789LL, 70000, 300, sizeof(int));
    xsltGenericError(xsltGenericErrorContext, "f[%f] [%.2f] [%8.3f] [%-8.1f] [%08.2f] [%.0f] e[%e] [%.2E] g[%g] [%g] [%g] [%g]\n", 1.5, 2.345, 3.14159, 2.25, -1.5, 2.5, 12345.678, 0.00012, 0.0001, 100000.0, 1e6, 1e-5);
    xsltGenericDebug(xsltGenericDebugContext, "debug %d\n", 1);
    run("file", st, in, 0); xsltFreeStylesheet(st);
    fclose(f); xsltSetGenericDebugFunc((void *)"d", cap); xsltSetGenericErrorFunc((void *)"g", cap); t_cat(OUT); remove(OUT);
    printf("set %d %d\n", xsltGenericError == cap, xsltGenericDebug == cap); xsltGenericDebug(xsltGenericDebugContext, "seen %s\n", "once"); xsltSetGenericDebugFunc(NULL, NULL);
    /* The context line in all its shapes. */
    st = t_style(XSL("<xsl:template match='/' xmlns:f='urn:f'><o><xsl:value-of select='f:bad()'/><p/></o></xsl:template>"));
    nourl = t_doc("<r>\n<a/></r>", NULL); n = find(nourl->children, "a");
    xsltPrintErrorContext(NULL, NULL, NULL); xsltPrintErrorContext(NULL, st, NULL);
    xsltPrintErrorContext(NULL, NULL, (xmlNodePtr)in); xsltPrintErrorContext(NULL, NULL, (xmlNodePtr)nourl);
    xsltPrintErrorContext(NULL, NULL, find(in->children, "b")); xsltPrintErrorContext(NULL, st, n);
    xsltPrintErrorContext(NULL, NULL, find(in->children, "text")); xsltPrintErrorContext(NULL, NULL, (xmlNodePtr)find(in->children, "a")->properties);
    n = xmlNewNode(NULL, BAD_CAST "loose"); xsltPrintErrorContext(NULL, NULL, n); xmlFreeNode(n);
    c = xsltNewTransformContext(st, in); printf("state %d\n", c->state); xsltPrintErrorContext(c, NULL, NULL); printf("state %d\n", c->state);
    c->state = XSLT_STATE_STOPPED; xsltTransformError(c, st, in->children, "m %d\n", 5); printf("state %d\n", c->state); xsltFreeTransformContext(c);
    xsltTransformError(NULL, NULL, NULL, "no context %s\n", "100%s"); xsltTransformError(NULL, st, find(in->children, "b"), "with a style\n");
    /* From inside a run. */
    xsltRegisterExtModuleFunction(BAD_CAST "bad", BAD_CAST "urn:f", fn_bad);
    run("generic", st, in, 0); run("own", st, in, 1);
    xsltFreeStylesheet(st); xmlFreeDoc(in); xmlFreeDoc(nourl);
    xsltSetGenericErrorFunc(NULL, NULL);
    printf("set %d %d\n", xsltGenericError != NULL, xsltGenericDebug != NULL);
    return t_done();
}
