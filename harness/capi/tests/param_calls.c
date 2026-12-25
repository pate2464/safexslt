/* What parameters given one by one report at the call, and which global variables a host can read afterwards. */
#include "t.h"
#include <stdarg.h>
static void say(const char *who, const char *fmt, va_list ap) { char b[2000]; vsnprintf(b, sizeof b, fmt, ap); printf("  %s: %s%s", who, b, *b && b[strlen(b) - 1] == '\n' ? "" : "|\n"); }
static void xml_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxml2", f, ap); va_end(ap); }
static void xslt_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxslt", f, ap); va_end(ap); }
static void own(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("context", f, ap); va_end(ap); }
static void look(xsltTransformContextPtr c, const char *n, const char *uri) {
    xmlXPathObjectPtr o = xsltVariableLookup(c, BAD_CAST n, BAD_CAST uri); xmlChar *s; int i;
    if (!o) { printf(" %s = NULL, state %d\n", n, c->state); return; }
    s = xmlXPathCastToString(o); printf(" %s = type %d '%s'", n, o->type, t_s(s)); xmlFree(s);
    if (o->type == XPATH_NODESET && o->nodesetval) for (i = 0; i < o->nodesetval->nodeNr; i++) {
        xmlNodePtr k = o->nodesetval->nodeTab[i];
        printf(" [%d %s of %s]", k->type, k->type == XML_DOCUMENT_NODE ? "-" : t_s(k->name), k->doc && k->doc->children && k->doc->children->name ? t_s(k->doc->children->name) : "-");
    }
    printf("\n"); xmlXPathFreeObject(o);
}
static void one(xsltTransformContextPtr c, const char *n, const char *v, int eval) {
    int rc = eval ? xsltEvalOneUserParam(c, BAD_CAST n, BAD_CAST v) : xsltQuoteOneUserParam(c, BAD_CAST n, BAD_CAST v);
    printf("%s %s=%s: %d, state %d\n", eval ? "eval" : "quote", n, v, rc, c->state);
    c->state = XSLT_STATE_OK;
}
static void calls(int handler) {
    xsltStylesheetPtr st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:q='urn:q'>"
        "<xsl:variable name='v' select='1'/><xsl:variable name='q:w' select='2'/><xsl:param name='p' select='3'/><xsl:param name='q:p'/>"
        "<xsl:template match='/'><o a='{$v}' b='{$q:w}' c='{$p}' d='{$q:p}'/></xsl:template></xsl:stylesheet>");
    xmlDocPtr in = t_doc("<r><i>5</i></r>", "in.xml"), res; xsltTransformContextPtr c = xsltNewTransformContext(st, in);
    static const char *row[][2] = {{"v", "1+"}, {"v", "9"}, {"q:w", "$nothing"}, {"{urn:q}w", "8"}, {"w", "1+"}, {"p", "1 +"}, {"p", "$nothing"}, {"p", "q:x"}, {"p", "missing()"},
        {"p", "q:f()"}, {"p", "count(1)"}, {"p", "string(1, 2)"}, {"p", "/r/i"}, {"p", "7"}, {"p", "1+"}, {"{urn:q", "1"}, {"{urn:q", "2"}, {"none:z", "'z'"}, {"z", "1"}, {"q:p", "$p + 1"}, {"{urn:q}p", "0"},
        {"a:b:c", "1"}, {":x", "1"}, {"", "1"}, {"doc", "document('other.xml')/other/@k | document('other.xml')"}, {"n", "count($doc) + count($p)"}, {"last", "position() + last()"}, {NULL, NULL}};
    int i;
    t_put("other.xml", "<other k='v'><x/>t</other>");
    printf("== calls, handler %d\n", handler);
    if (handler) xsltSetTransformErrorFunc(c, NULL, own);
    for (i = 0; row[i][0]; i++) one(c, row[i][0], row[i][1], 1);
    one(c, "v", "x", 0); one(c, "p", "x", 0); one(c, "{u", "x", 0); one(c, "n:y", "it's", 0); one(c, "y", "x", 0);
    look(c, "p", NULL); look(c, "v", NULL); look(c, "z", NULL); look(c, "{urn:q", NULL); look(c, "y", NULL); look(c, "p", "urn:q"); look(c, "last", NULL); look(c, "doc", NULL); look(c, "n", NULL);
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); printf("state %d\n", c->state); t_show("applied", res, st); if (res) xmlFreeDoc(res);
    look(c, "p", NULL); look(c, "v", NULL); look(c, "w", "urn:q"); look(c, "doc", NULL); remove("other.xml");
    xsltFreeTransformContext(c); xmlFreeDoc(in); xsltFreeStylesheet(st);
}
static void globals(int apply) {
    xsltStylesheetPtr st; xmlDocPtr in, res; xsltTransformContextPtr c;
    t_put("other.xml", "<other k='v'><x/>t</other>");
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:f='urn:none'>"
        "<xsl:variable name='first' select='1'/><xsl:variable name='bad' select='f:none()'/><xsl:variable name='after' select='$first + 1'/><xsl:variable name='uses' select='$bad'/>"
        "<xsl:variable name='doc' select=\"document('other.xml')\"/><xsl:variable name='nodes' select=\"/r/i | document('other.xml')/other/x\"/>"
        "<xsl:variable name='attr' select=\"document('other.xml')/other/@k\"/><xsl:template match='/'><o/></xsl:template></xsl:stylesheet>");
    in = t_doc("<r><i>5</i></r>", "in.xml"); c = xsltNewTransformContext(st, in);
    printf("== globals, %s\n", apply ? "by a run" : "by a call");
    if (apply) { res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); printf("result %d, state %d\n", res != NULL, c->state); if (res) xmlFreeDoc(res); }
    else { c->globalVars = xmlHashCreate(20); printf("rc %d, state %d\n", xsltEvalGlobalVariables(c), c->state); }
    look(c, "first", NULL); look(c, "after", NULL); look(c, "doc", NULL); look(c, "nodes", NULL); look(c, "attr", NULL);
    xsltFreeTransformContext(c); xmlFreeDoc(in); xsltFreeStylesheet(st); remove("other.xml");
}
int main(void) {
    t_init(); xmlSetGenericErrorFunc(NULL, xml_generic); xsltSetGenericErrorFunc(NULL, xslt_generic);
    calls(0); calls(1); globals(0); globals(1);
    return t_done();
}
