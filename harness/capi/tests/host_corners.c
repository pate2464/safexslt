/* Functions of the library that a host calls outside a run, with odd arguments, or from inside a callback. */
#include "t.h"
#include <stdarg.h>
#include <libxslt/pattern.h>
#include <libxslt/keys.h>
#include <libxslt/functions.h>
static void say(void *c, const char *f, ...) { char b[2000]; va_list ap; (void)c; va_start(ap, f); vsnprintf(b, sizeof b, f, ap); va_end(ap); printf("  message: %s%s", b, *b && b[strlen(b) - 1] == '\n' ? "" : "|\n"); }
static void show(const char *l, xmlXPathObjectPtr o) {
    xmlChar *s; int k; if (!o) { printf("%s: NULL\n", l); return; }
    s = xmlXPathCastToString(o); printf("%s: %d [%s]", l, o->type, t_s(s)); xmlFree(s);
    if ((o->type == XPATH_NODESET || o->type == XPATH_XSLT_TREE) && o->nodesetval) for (k = 0; k < o->nodesetval->nodeNr; k++) printf(" %d", o->nodesetval->nodeTab[k]->type);
    printf("\n"); xmlXPathFreeObject(o);
}
#define SHEET "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' xmlns:p='urn:p' extension-element-prefixes='e'>"
static void outside(void) {
    static const char *e[] = {"position()", "last()", "position() = 1", "1", "-1", "0", "true()", "name()", "count(.)", "/r/i[2]", "$g", "$none", "$p:none", "current()", "p:x", "p:x()", "nope()", "1 +", "generate-id() = generate-id(/r)", "format-number(5, '00')", NULL};
    xsltStylesheetPtr st = t_style(SHEET "<xsl:key name='k' match='i' use='.'/><xsl:variable name='g' select='count(//i)'/><xsl:template match='/'/></xsl:stylesheet>");
    xmlDocPtr in = t_doc("<r><i>1</i><i>2</i></r>", "in.xml"); xsltTransformContextPtr c; int i, k;
    for (k = 1; k < 4; k++) {
        c = xsltNewTransformContext(st, in); printf("== outside a run, %d: node %d, inst %d\n", k, c->node != NULL, c->inst != NULL);
        c->inst = k == 3 ? NULL : xmlDocGetRootElement(st->doc); c->node = k == 1 ? (xmlNodePtr)in : xmlDocGetRootElement(in);
        for (i = 0; e[i]; i++) {
            xmlXPathCompExprPtr x = xmlXPathCompile(BAD_CAST e[i]); xmlChar *s; int r;
            c->state = XSLT_STATE_OK; r = xsltEvalXPathPredicate(c, x, NULL, 0); printf("%s: predicate %d state %d", e[i], r, c->state);
            c->state = XSLT_STATE_OK; s = xsltEvalXPathString(c, x); printf(", string [%s] state %d\n", t_s(s), c->state); if (s) xmlFree(s); if (x) xmlXPathFreeCompExpr(x);
        }
        c->state = XSLT_STATE_OK; show("lookup none", xsltVariableLookup(c, BAD_CAST "none", NULL)); show("xpath lookup none", xsltXPathVariableLookup(c, BAD_CAST "none", BAD_CAST "urn:x")); printf("state %d\n", c->state);
        c->state = XSLT_STATE_OK; show("eval none", xmlXPathEval(BAD_CAST "$none", c->xpathCtxt)); printf("state %d\n", c->state);
        xsltFreeTransformContext(c);
    }
    xsltFreeStylesheet(st); xmlFreeDoc(in);
}
static void patterns(void) {
    static const char *p[] = {"", " ", "|", "a|", "|a", "a[", "@x[-1]", "@*[1]", "i[1]", "i[position() = 2]", "i[last()]", "p:a", "p:i", "q:i", "id('x')", "i[current() = 2]", "node()", "comment()|processing-instruction('t')", "/", "/r", "//i", "a\nb[", "i[. = '|']", "text()[. = '2']", NULL};
    xsltStylesheetPtr st = t_style(SHEET "<xsl:key name='k' match='i' use='.'/><xsl:variable name='g' select='1'/><xsl:template match='/'/></xsl:stylesheet>");
    xmlDocPtr in = t_doc("<r xmlns:p='urn:p' x='1' y='2'><i id='x'>1</i><i>2</i><p:i/><!--c--><?t x?><!--d--></r>", "in.xml"); xmlNodePtr r = xmlDocGetRootElement(in), n; xsltTransformContextPtr c = xsltNewTransformContext(st, in); int i, k;
    printf("== patterns\n");
    for (k = 0; k < 4; k++) for (i = -1; (i < 0 || p[i]) && (k != 1 || i < 0); i++) { /* without an element only NULL: the library looks for namespaces in it */
        xsltCompMatchPtr m = xsltCompilePattern(i < 0 ? NULL : BAD_CAST p[i], in, k == 1 ? NULL : k == 2 ? xmlDocGetRootElement(st->doc) : r, k == 3 ? NULL : st, k == 3 ? c : k == 2 ? NULL : c); xmlAttrPtr a;
        printf("%d '%s'%s", k, i < 0 ? "NULL" : p[i], m ? "" : ": no pattern\n"); if (!m) continue;
        printf(" /%d r%d", xsltTestCompMatchList(c, (xmlNodePtr)in, m), xsltTestCompMatchList(c, r, m));
        for (a = r->properties; a; a = a->next) printf(" @%d", xsltTestCompMatchList(c, (xmlNodePtr)a, m));
        for (n = r->children; n; n = n->next) printf(" %d", xsltTestCompMatchList(c, n, m));
        n = r->children->next->children; printf(" t%d state %d\n", xsltTestCompMatchList(c, n, m), c->state); c->state = XSLT_STATE_OK; xsltFreeCompMatchList(m);
    }
    xsltFreeTransformContext(c); xsltFreeStylesheet(st); xmlFreeDoc(in);
}
static xsltDocLoaderFunc own;
static void inside(const char *who, xsltTransformContextPtr c) {
    xmlXPathCompExprPtr x = xmlXPathCompile(BAD_CAST "concat($v, name(), position(), last())"); xmlChar *s; xmlNodeSetPtr k;
    printf("%s: node %s inst %s\n", who, c->node ? t_s(c->node->name) : "none", c->inst ? t_s(c->inst->name) : "none");
    s = xsltEvalXPathString(c, x); printf(" string [%s]\n", t_s(s)); if (s) xmlFree(s); xmlXPathFreeCompExpr(x);
    show(" v", xsltVariableLookup(c, BAD_CAST "v", NULL)); show(" t", xsltVariableLookup(c, BAD_CAST "t", NULL)); show(" g", xsltVariableLookup(c, BAD_CAST "g", NULL)); show(" gt", xsltVariableLookup(c, BAD_CAST "gt", NULL));
    k = xsltGetKey(c, BAD_CAST "k", NULL, BAD_CAST "2"); printf(" key %d\n", k ? k->nodeNr : -1);
    if (c->inst) {
        static const char *p[] = {"i", "i[$v = concat('v', .)]", "i[2]", "key('k', '2')", "i[key('k', .)]", "i[current() = 2]", "i[$none]", "r/i[position() = last()]", "/", "b", NULL}; int j;
        for (j = 0; p[j]; j++) {
            xsltCompMatchPtr m = j == 6 ? NULL : xsltCompilePattern(BAD_CAST p[j], c->inst->doc, c->inst, c->style, c); xmlNodePtr n;
            printf(" pattern %s:", p[j]); for (n = xmlDocGetRootElement(c->document->doc)->children; m && n; n = n->next) printf(" %d", xsltTestCompMatchList(c, n, m));
            printf(" current %d", m ? xsltTestCompMatchList(c, c->node, m) : -1); printf(" /%d inst %d state %d\n", m ? xsltTestCompMatchList(c, (xmlNodePtr)c->document->doc, m) : -1, m ? xsltTestCompMatchList(c, c->inst, m) : -1, c->state);
            if (m) xsltFreeCompMatchList(m);
        }
        s = xsltAttrTemplateValueProcessNode(c, BAD_CAST "<{$v}{$g}>", c->inst); printf(" avt [%s]\n", t_s(s)); if (s) xmlFree(s); }
}
static xmlDocPtr load(const xmlChar *u, xmlDictPtr d, int o, void *c, xsltLoadType t) {
    printf("load %s type %d opt %d ctxt %d dict %d\n", strrchr((const char *)u, '/') ? strrchr((const char *)u, '/') + 1 : (const char *)u, t, o, c != NULL, d != NULL);
    if (t == XSLT_LOAD_DOCUMENT) inside("loader", c);
    if (strstr((const char *)u, "virtual.xsl")) { const char *s = SHEET "<xsl:import href='second.xsl'/><xsl:template match='/'><v/></xsl:template></xsl:stylesheet>"; return xmlReadMemory(s, (int)strlen(s), (const char *)u, NULL, o); }
    if (strstr((const char *)u, "second.xsl")) { const char *s = SHEET "<xsl:output omit-xml-declaration='yes'/></xsl:stylesheet>"; return xmlReadMemory(s, (int)strlen(s), (const char *)u, NULL, o); }
    if (strstr((const char *)u, "mem.xml")) return xmlReadMemory("<m>5</m>", 8, (const char *)u, NULL, o);
    return own(u, d, o, c, t);
}
static void el(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) {
    xsltStackElem a; (void)p; inside("element", c);
    printf(" body:\n"); xsltApplyOneTemplate(c, n, i->children, NULL, NULL); printf(" state %d\n", c->state);
    if (c->state != XSLT_STATE_OK) { xsltApplyOneTemplate(c, n, i->children, NULL, NULL); return; }
    memset(&a, 0, sizeof a); a.name = xmlDictLookup(c->dict, BAD_CAST "given", -1); a.computed = 1; a.value = xmlXPathNewCString("G"); a.context = c;
    xsltApplyOneTemplate(c, n, i->children, NULL, &a); show(" given", xsltVariableLookup(c, BAD_CAST "given", NULL)); xmlXPathFreeObject(a.value);
}
static int nested, calls, most;
static void deep(xmlXPathParserContextPtr p, int n) { /* calls itself until the library stops it */
    xsltTransformContextPtr c = xsltXPathGetTransformContext(p); (void)n; calls++; if (++nested > most) most = nested;
    xmlXPathFreeObject(valuePop(p)); xsltApplyOneTemplate(c, c->node, c->inst, NULL, NULL); nested--; valuePush(p, xmlXPathNewCString("d"));
}
static void deep_eval(xmlXPathParserContextPtr p, int n) { /* the same through an expression */
    xmlXPathCompExprPtr x = xmlXPathCompile(BAD_CAST "concat(e:deeper(), '')"); xmlNs ns; xmlNsPtr l[2]; xmlChar *s; xsltTransformContextPtr c = xsltXPathGetTransformContext(p); (void)n;
    memset(&ns, 0, sizeof ns); ns.type = XML_LOCAL_NAMESPACE; ns.href = BAD_CAST "urn:e"; ns.prefix = BAD_CAST "e"; l[0] = &ns; l[1] = NULL;
    calls++; if (++nested > most) most = nested;
    s = xsltEvalXPathStringNs(c, x, 1, l); if (s) xmlFree(s); xmlXPathFreeCompExpr(x); nested--; valuePush(p, xmlXPathNewCString("d"));
}
static void fn(xmlXPathParserContextPtr p, int n) {
    xsltTransformContextPtr c = xsltXPathGetTransformContext(p); int k; (void)n;
    for (k = 0; k < n; k++) show("argument", valuePop(p));
    inside("function", c); if (nested++ < 2) { printf(" body:\n"); xsltApplyOneTemplate(c, c->node, c->inst->prev, NULL, NULL); } /* the body has this call again */
    nested--;
    valuePush(p, xmlXPathNewCString("f"));
}
static void callbacks(void) {
    xmlDocPtr in = t_doc("<r><i>1</i><i>2</i></r>", "in.xml"), res; xsltStylesheetPtr st; FILE *f; xsltTransformContextPtr c; int k; char line[300];
    xsltRegisterExtModuleElement(BAD_CAST "el", BAD_CAST "urn:e", NULL, el); xsltRegisterExtModuleFunction(BAD_CAST "fn", BAD_CAST "urn:e", fn); xsltSetLoaderFunc(load);
    printf("== a stylesheet of the loader\n"); st = xsltParseStylesheetFile(BAD_CAST "virtual.xsl"); res = st ? xsltApplyStylesheet(st, in, NULL) : NULL; if (st) t_show("virtual", res, st); if (res) xmlFreeDoc(res); if (st) xsltFreeStylesheet(st);
    printf("== callbacks\n");
    st = t_style(SHEET "<xsl:key name='k' match='i' use='.'/><xsl:variable name='g' select='count(//i)'/><xsl:variable name='gt'><q>G</q></xsl:variable>"
        "<xsl:template match='r'><xsl:param name='given'/><o><xsl:apply-templates select='i'/></o></xsl:template><xsl:template match='i'><xsl:variable name='v' select='concat(\"v\", .)'/><xsl:variable name='t'><b>T</b>x</xsl:variable>"
        "<e:el><w><xsl:value-of select='$v'/><xsl:if test='position() = 3'><xsl:message terminate='yes'>stop</xsl:message></xsl:if></w></e:el>"
        "<b/><xsl:value-of select='e:fn($t, $gt, ., .)'/><xsl:value-of select='document(\"mem.xml\")'/></xsl:template></xsl:stylesheet>");
    res = xsltApplyStylesheet(st, in, NULL); t_show("callbacks", res, st); if (res) xmlFreeDoc(res);
    xmlNewChild(xmlDocGetRootElement(in), NULL, BAD_CAST "i", BAD_CAST "3");
    res = xsltApplyStylesheet(st, in, NULL); t_show("stopped", res, st); if (res) xmlFreeDoc(res); xsltFreeStylesheet(st);
    xsltRegisterExtModuleFunction(BAD_CAST "deep", BAD_CAST "urn:e", deep); xsltRegisterExtModuleFunction(BAD_CAST "deeper", BAD_CAST "urn:e", deep_eval);
    for (k = 0; k < 2; k++) {
        calls = most = nested = 0; printf("== a function that calls itself %d\n", k);
        st = t_style(k ? SHEET "<xsl:template match='r'><o><xsl:value-of select='e:deeper()'/></o></xsl:template></xsl:stylesheet>" : SHEET "<xsl:template match='r'><o><xsl:value-of select='e:deep(1)'/></o></xsl:template></xsl:stylesheet>");
        res = xsltApplyStylesheet(st, in, NULL); t_show("deep", res, st); printf("%d calls, %d at once\n", calls, most); if (res) xmlFreeDoc(res); xsltFreeStylesheet(st);
    }
    printf("== one context twice\n");
    st = t_style(XSL("<xsl:template match='r'><xsl:apply-templates/></xsl:template><xsl:template match='i'><n/></xsl:template>")); c = xsltNewTransformContext(st, in); f = fopen("prof.txt", "wb");
    for (k = 0; k < 2; k++) { res = xsltApplyStylesheetUser(st, in, NULL, NULL, f, c); printf("result %d state %d\n", res != NULL, c->state); if (res) xmlFreeDoc(res); }
    fclose(f); f = fopen("prof.txt", "rb");
    { int root = 0, item = 0; /* the order of the table depends on the time each took */
    while (fgets(line, sizeof line, f)) { int no, calls; char match[100]; if (sscanf(line, "%d %99s %d", &no, match, &calls) == 3) { if (!strcmp(match, "r")) root = calls; if (!strcmp(match, "i")) item = calls; } }
    printf("profile r %d, i %d\n", root, item); }
    fclose(f); remove("prof.txt"); xsltFreeTransformContext(c); xsltFreeStylesheet(st); xmlFreeDoc(in);
}
static void *init(xsltStylesheetPtr s, const xmlChar *u) { printf("style init %s from %s\n", t_s(u), t_s(s->doc ? s->doc->URL : NULL)); return NULL; }
static void order(void) {
    static const char *u[] = {"urn:a", "urn:b", "urn:c", "urn:d", "urn:x"}; int i; xsltStylesheetPtr st;
#define PART(pre, uri, body) "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:" pre "='" uri "' extension-element-prefixes='" pre "'>" body "</xsl:stylesheet>"
    for (i = 0; i < 5; i++) xsltRegisterExtModuleFull(BAD_CAST u[i], NULL, NULL, init, NULL);
    t_put("hc_a.xsl", PART("a", "urn:a", "<xsl:include href='hc_c.xsl'/>")); t_put("hc_b.xsl", PART("b", "urn:b", "")); t_put("hc_c.xsl", PART("c", "urn:c", "")); t_put("hc_d.xsl", PART("d", "urn:d", ""));
    printf("== order\n"); st = t_style(PART("x", "urn:x", "<xsl:import href='hc_a.xsl'/><xsl:include href='hc_b.xsl'/><xsl:include href='hc_d.xsl'/><xsl:template match='/'/>")); if (st) xsltFreeStylesheet(st);
    remove("hc_a.xsl"); remove("hc_b.xsl"); remove("hc_c.xsl"); remove("hc_d.xsl");
}
int main(int n, char **v) {
    int only = n > 1 ? atoi(v[1]) : 0; /* one part alone, for debugging */
    t_init(); xmlSetGenericErrorFunc(NULL, say); xsltSetGenericErrorFunc(NULL, say); own = xsltDocDefaultLoader;
    if (!only || only == 1) outside();
    if (!only || only == 2) patterns();
    if (!only || only == 3) order();
    if (!only || only == 4) callbacks();
    return t_done();
}
