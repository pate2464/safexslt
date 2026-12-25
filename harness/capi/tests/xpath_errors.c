/* Which handler hears what when an expression fails while a stylesheet runs, and in which order. */
#include "t.h"
#include <stdarg.h>
static void say(const char *who, const char *fmt, va_list ap) { char b[2000]; vsnprintf(b, sizeof b, fmt, ap); printf("  %s: %s%s", who, b, *b && b[strlen(b) - 1] == '\n' ? "" : "|\n"); }
static void xml_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxml2", f, ap); va_end(ap); }
static void xslt_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxslt", f, ap); va_end(ap); }
static void own(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("context", f, ap); va_end(ap); }
static void structured(void *u, xmlErrorPtr e) {
    (void)u; printf("  structured: domain %d code %d level %d str1 %s int1 %d node %s: %s", e->domain, e->code, e->level, t_s(BAD_CAST e->str1), e->int1, e->node ? t_s(((xmlNodePtr)e->node)->name) : "-", e->message ? e->message : "\n");
}
static void f_none(xmlXPathParserContextPtr p, int n) { while (n--) xmlXPathFreeObject(valuePop(p)); }
static void f_two(xmlXPathParserContextPtr p, int n) { f_none(p, n); valuePush(p, xmlXPathNewFloat(1)); valuePush(p, xmlXPathNewFloat(2)); }
static void f_raise(xmlXPathParserContextPtr p, int n) { f_none(p, n); xmlXPathSetArityError(p); }
static void f_type(xmlXPathParserContextPtr p, int n) { f_none(p, n); xmlXPathSetTypeError(p); }
static void run(const char *expr, int how, int attr) {
    char s[4000]; xsltStylesheetPtr st; xmlDocPtr in, res; xsltTransformContextPtr c;
    snprintf(s, sizeof s, attr ? "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:f='urn:f'><xsl:template match='/r'><o a='{%s}'/></xsl:template></xsl:stylesheet>"
        : "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:f='urn:f'><xsl:template match='/r'><o><xsl:value-of select=\"%s\"/></o></xsl:template></xsl:stylesheet>", expr);
    printf("-- %s, %s%s\n", expr, how == 0 ? "generic" : how == 1 ? "context" : "structured", attr ? ", attribute" : "");
    st = t_style(s); if (!st) { printf("no stylesheet\n"); return; }
    in = t_doc("<r><i/></r>", "in.xml"); c = xsltNewTransformContext(st, in);
    if (how == 1) xsltSetTransformErrorFunc(c, NULL, own);
    if (how == 2) xmlSetStructuredErrorFunc(NULL, structured);
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); xmlSetStructuredErrorFunc(NULL, NULL);
    printf("state %d result %d\n", c->state, res != NULL);
    if (res) xmlFreeDoc(res);
    xsltFreeTransformContext(c); xmlFreeDoc(in); xsltFreeStylesheet(st);
}
int main(void) {
    static const char *exprs[] = {"f:none()", "f:two(1, 2)", "f:raise()", "f:type(i)", "f:missing()", "missing()", "$nothing", "nope:x", "count(1)", "count()", "concat(1)", "string-length(1, 2)", "id()", "sum('a')", "1 | 2", "key('k')", "document()", "format-number(1)", "generate-id(1)", NULL};
    int i, how;
    t_init(); xmlSetGenericErrorFunc(NULL, xml_generic); xsltSetGenericErrorFunc(NULL, xslt_generic);
    xsltRegisterExtModuleFunction(BAD_CAST "none", BAD_CAST "urn:f", f_none); xsltRegisterExtModuleFunction(BAD_CAST "two", BAD_CAST "urn:f", f_two);
    xsltRegisterExtModuleFunction(BAD_CAST "raise", BAD_CAST "urn:f", f_raise); xsltRegisterExtModuleFunction(BAD_CAST "type", BAD_CAST "urn:f", f_type);
    for (i = 0; exprs[i]; i++) for (how = 0; how < 3; how++) run(exprs[i], how, 0);
    for (i = 0; i < 8; i++) run(exprs[i], 0, 1);
    return t_done();
}
