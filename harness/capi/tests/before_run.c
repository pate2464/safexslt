/* What a host asks of a context before its run or in place of one, patterns for nodes of another document, and which
 * thread the callbacks run on. */
#include "t.h"
#include <libxslt/pattern.h>
#include <libxslt/keys.h>
#ifdef _WIN32
#include <windows.h>
#define THREAD ((unsigned long)GetCurrentThreadId())
#else
#include <pthread.h>
#define THREAD ((unsigned long)pthread_self())
#endif
#include <stdarg.h>
static unsigned long mine;
static void where(const char *who) { printf("%s: %s thread\n", who, THREAD == mine ? "the host's" : "another"); }
static void say(void *c, const char *f, ...) {
    char b[2000]; va_list ap; (void)c; va_start(ap, f); vsnprintf(b, sizeof b, f, ap); va_end(ap);
    printf("  message%s: %s%s", THREAD == mine ? "" : " (another thread)", b, *b && b[strlen(b) - 1] == '\n' ? "" : "|\n");
}
static void show(const char *l, xmlXPathObjectPtr o) {
    xmlChar *s; if (!o) { printf("%s: NULL\n", l); return; }
    s = xmlXPathCastToString(o); printf("%s: %d [%s]", l, o->type, t_s(s)); xmlFree(s);
    if (o->type == XPATH_NODESET) printf(" %d nodes", o->nodesetval ? o->nodesetval->nodeNr : 0);
    printf("\n"); xmlXPathFreeObject(o);
}
#define SHEET "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' xmlns:p='urn:p' extension-element-prefixes='e'>"
static void failed_global(void) {
    xsltStylesheetPtr st = t_style(SHEET "<xsl:variable name='bad' select='nope()'/><xsl:variable name='uses' select='$bad'/><xsl:variable name='g' select='count(//i)'/><xsl:template match='/'/></xsl:stylesheet>");
    xmlDocPtr in = t_doc("<r><i>1</i></r>", "in.xml"); xsltTransformContextPtr c = xsltNewTransformContext(st, in); int k;
    printf("== a global variable that fails\n"); c->document = NULL; c->node = (xmlNodePtr)in; c->initialContextDoc = in; c->initialContextNode = (xmlNodePtr)in;
    c->globalVars = xmlHashCreate(20); printf("all: %d state %d\n", xsltEvalGlobalVariables(c), c->state);
    for (k = 0; k < 2; k++) {
        c->state = XSLT_STATE_OK; show("bad", xsltVariableLookup(c, BAD_CAST "bad", NULL)); printf("state %d\n", c->state);
        c->state = XSLT_STATE_OK; show("uses", xsltVariableLookup(c, BAD_CAST "uses", NULL)); printf("state %d\n", c->state);
        c->state = XSLT_STATE_OK; show("g", xsltVariableLookup(c, BAD_CAST "g", NULL)); printf("state %d\n", c->state);
    }
    xsltFreeTransformContext(c); xsltFreeStylesheet(st); xmlFreeDoc(in);
}
static void parameters(void) {
    static const char *e[] = {"count(//i)", "name()", "position()", "1 + 1", "'s'", "string(.)", "$g", "/r/i", NULL};
    xsltStylesheetPtr st = t_style(SHEET "<xsl:key name='k' match='i' use='.'/><xsl:variable name='g' select='7'/><xsl:param name='a'/><xsl:template match='/'><xsl:copy-of select='$a'/></xsl:template></xsl:stylesheet>");
    xmlDocPtr in = t_doc("<r><i>1</i></r>", "in.xml"), res; int i, r; printf("== parameters before a run\n");
    for (i = 0; e[i]; i++) {
        xsltTransformContextPtr c = xsltNewTransformContext(st, in); const char *p[3]; p[0] = "a"; p[1] = e[i]; p[2] = NULL;
        r = xsltEvalOneUserParam(c, BAD_CAST "a", BAD_CAST e[i]); printf("%s: %d state %d\n", e[i], r, c->state);
        show(" lookup", xsltVariableLookup(c, BAD_CAST "a", NULL)); c->state = XSLT_STATE_OK;
        res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); t_show(" run", res, st); xmlFreeDoc(res); xsltFreeTransformContext(c);
        res = xsltApplyStylesheet(st, in, p); t_show(" plain", res, st); xmlFreeDoc(res);
    }
    xsltFreeStylesheet(st); xmlFreeDoc(in);
}
static void keys(void) {
    xsltStylesheetPtr st = t_style(SHEET "<xsl:key name='k' match='i' use='.'/><xsl:variable name='g' select='1'/><xsl:template match='/'/></xsl:stylesheet>");
    xmlDocPtr in = t_doc("<r><i>1</i><i>2</i></r>", "in.xml"); xsltTransformContextPtr c = xsltNewTransformContext(st, in); int k;
    static const char *e[] = {"count(key('k', '1'))", "count(key('none', '1'))", "count(key('k', //i))", NULL}, *p[] = {"key('k', '1')", "i[$g = 1]", "i[key('k', .)]", "i", NULL};
    c->node = (xmlNodePtr)in; c->inst = xmlDocGetRootElement(st->doc); printf("== keys before a run\n");
    for (k = 0; e[k]; k++) { xmlXPathCompExprPtr x = xmlXPathCompile(BAD_CAST e[k]); xmlChar *s = xsltEvalXPathString(c, x); printf("%s: [%s] state %d\n", e[k], t_s(s), c->state); if (s) xmlFree(s); xmlXPathFreeCompExpr(x); c->state = XSLT_STATE_OK; }
    for (k = 0; p[k]; k++) {
        xsltCompMatchPtr m = xsltCompilePattern(BAD_CAST p[k], st->doc, c->inst, st, c); xmlNodePtr n = xmlDocGetRootElement(in)->children;
        printf("pattern %s: %d state %d", p[k], xsltTestCompMatchList(c, n, m), c->state); c->state = XSLT_STATE_OK; printf(" then %d state %d\n", xsltTestCompMatchList(c, n->next, m), c->state); c->state = XSLT_STATE_OK; xsltFreeCompMatchList(m);
    }
    { xmlNodeSetPtr s = xsltGetKey(c, BAD_CAST "k", NULL, BAD_CAST "1"); printf("xsltGetKey: %d\n", s ? s->nodeNr : -1); }
    { xmlDocPtr res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); xmlXPathCompExprPtr x = xmlXPathCompile(BAD_CAST e[0]); xmlChar *s; xmlFreeDoc(res);
      c->node = (xmlNodePtr)in; c->inst = xmlDocGetRootElement(st->doc); s = xsltEvalXPathString(c, x); printf("after a run: [%s]\n", t_s(s)); if (s) xmlFree(s); xmlXPathFreeCompExpr(x); }
    xsltFreeTransformContext(c); xsltFreeStylesheet(st); xmlFreeDoc(in);
}
static void outside_nodes(void) {
    static const char *p[] = {"q", "*", "node()", "text()", "@a", "@*", "r/q", "/", "/q", "/r", "q/i", "//i", "i", "q[1]", "q[i]", "i[. = 'x']", "comment()", "processing-instruction()", "p:x", "p:*", "q|i", NULL};
    xsltStylesheetPtr st = t_style(SHEET "<xsl:template match='/'/></xsl:stylesheet>"); xmlDocPtr in = t_doc("<r><i>1</i></r>", "in.xml"), other = t_doc("<q a='b'><i>x</i></q>", "other.xml");
    xsltTransformContextPtr c = xsltNewTransformContext(st, in); xmlNodePtr n[3]; int i, k;
    n[0] = xmlDocGetRootElement(other); n[1] = n[0]->children; n[2] = (xmlNodePtr)other;
    printf("== patterns for nodes of another document\n");
    for (k = 0; p[k]; k++) {
        xsltCompMatchPtr m = xsltCompilePattern(BAD_CAST p[k], st->doc, xmlDocGetRootElement(st->doc), st, c); printf("%s:", p[k]);
        for (i = 0; i < 3; i++) printf(" %d", xsltTestCompMatchList(c, n[i], m));
        printf(" state %d\n", c->state); c->state = XSLT_STATE_OK; xsltFreeCompMatchList(m);
    }
    xsltFreeTransformContext(c); xsltFreeStylesheet(st); xmlFreeDoc(in); xmlFreeDoc(other);
}
static xmlNodePtr kept;
static void fn(xmlXPathParserContextPtr p, int n) { /* nodes of a variable go in, the same nodes come out */
    xmlXPathObjectPtr o = valuePop(p); (void)n; where("function");
    if (o->nodesetval && o->nodesetval->nodeNr) { xmlNodePtr q = o->nodesetval->nodeTab[0]; printf("  %s of %s, parent %d, next %s, %s\n", t_s(q->name), q->doc && q->doc->name ? q->doc->name : "a document", q->parent != NULL, q->next ? t_s(q->next->name) : "-", kept == q ? "the same as before" : "new"); kept = q; }
    valuePush(p, o);
}
static void el(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) { (void)p; where("element"); xsltApplyOneTemplate(c, n, i->children, NULL, NULL); }
static void sorter(xsltTransformContextPtr c, xmlNodePtr *s, int n) { where("sort"); xsltDefaultSortFunction(c, s, n); }
static xsltDocLoaderFunc own;
static xmlDocPtr load(const xmlChar *u, xmlDictPtr d, int o, void *c, xsltLoadType t) { where("loader"); if (strstr((const char *)u, "mem.xml")) return xmlReadMemory("<m>5</m>", 8, (const char *)u, NULL, o); return own(u, d, o, c, t); }
static int check(xsltSecurityPrefsPtr s, xsltTransformContextPtr c, const char *v) { (void)s; (void)c; (void)v; where("security"); return 0; }
static void threads(void) {
    xmlDocPtr in = t_doc("<r><i>2</i><i>1</i></r>", "in.xml"), res; xsltStylesheetPtr st; xsltTransformContextPtr c; xsltSecurityPrefsPtr s = xsltNewSecurityPrefs();
    printf("== threads\n"); own = xsltDocDefaultLoader; xsltSetLoaderFunc(load); xsltSetSortFunc(sorter); xsltSetSecurityPrefs(s, XSLT_SECPREF_WRITE_FILE, check);
    xsltRegisterExtModuleElement(BAD_CAST "el", BAD_CAST "urn:e", NULL, el); xsltRegisterExtModuleFunction(BAD_CAST "fn", BAD_CAST "urn:e", fn);
    xsltRegisterAllExtras();
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' xmlns:x='http://xmlsoft.org/XSLT/namespace' extension-element-prefixes='e' exclude-result-prefixes='x'><xsl:output omit-xml-declaration='yes'/><xsl:template match='/'><xsl:variable name='v'><q>1</q><z/></xsl:variable><o><xsl:copy-of select='e:fn(x:node-set($v)/q)'/><xsl:value-of select='e:fn($v)'/><e:el><b/></e:el><xsl:for-each select='//i'><xsl:sort/><xsl:value-of select='.'/></xsl:for-each>"
        "<xsl:value-of select='document(\"mem.xml\")'/><xsl:message>hello</xsl:message><xsl:document href='no.xml'><a/></xsl:document></o></xsl:template></xsl:stylesheet>");
    c = xsltNewTransformContext(st, in); xsltSetCtxtSecurityPrefs(s, c); res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); t_show("run", res, st); printf("state %d\n", c->state);
    xmlFreeDoc(res); xsltFreeTransformContext(c); xsltFreeSecurityPrefs(s); xsltFreeStylesheet(st); xmlFreeDoc(in); xsltSetLoaderFunc(NULL); xsltSetSortFunc(NULL);
}
static void tree_path(void) { /* a function gives back the tree it got: no path can start there */
    static const char *e[] = {"e:fn($v)/q", "count(e:fn($v))", "e:fn($v) = 'a'", "e:fn($v) | /r", "boolean(e:fn($v))", "e:fn($v)[1]", NULL}; int k; xmlDocPtr in = t_doc("<r/>", "in.xml");
    printf("== a tree that comes back\n"); xsltRegisterExtModuleFunction(BAD_CAST "fn", BAD_CAST "urn:e", fn);
    for (k = 0; e[k]; k++) {
        char b[1000]; xsltStylesheetPtr st; xmlDocPtr res; snprintf(b, sizeof b, SHEET "<xsl:output omit-xml-declaration='yes'/><xsl:template match='/'><xsl:variable name='v'><q>a</q></xsl:variable><o><xsl:copy-of select=\"%s\"/></o></xsl:template></xsl:stylesheet>", e[k]);
        st = t_style(b); kept = NULL; res = xsltApplyStylesheet(st, in, NULL); t_show(e[k], res, st); xmlFreeDoc(res); xsltFreeStylesheet(st);
    }
    xmlFreeDoc(in);
}
int main(void) {
    t_init(); mine = THREAD; xsltSetGenericErrorFunc(NULL, say); xmlSetGenericErrorFunc(NULL, say);
    failed_global(); parameters(); keys(); outside_nodes(); tree_path(); threads();
    return t_done();
}
