/* xsltLoadDocument and xsltLoadStyleDocument called by a host, with the library's own loader; what a context answers before
 * its run and after it: parameters, keys, patterns. The real library can crash at a predicate on a node without a document. */
#include "t.h"
#include <libxslt/keys.h>
#include <libxslt/pattern.h>
#include <stdarg.h>
static void say(void *c, const char *m, ...) {
    va_list a; char b[600]; (void)c; va_start(a, m); vsnprintf(b, sizeof b, m, a); va_end(a); printf("[%s]", b);
}
static void entry(const char *what, xsltDocumentPtr d, void *list) {
    xmlChar *s = NULL; int n = 0;
    if (d) xmlDocDumpMemory(d->doc, &s, &n);
    printf("%s: %s main=%d first=%d %s\n", what, d ? t_s(d->doc->URL) : "none", d ? d->main : -1, d && d == list, s ? (char *)s : "");
    if (s) xmlFree(s);
}
static int no(xsltSecurityPrefsPtr s, xsltTransformContextPtr c, const char *v) { (void)s; (void)c; (void)v; return 0; }
static xmlXPathObjectPtr eval(xsltTransformContextPtr c, const char *e) { return xmlXPathEval((const xmlChar *)e, c->xpathCtxt); }
int main(void) {
    xsltStylesheetPtr st; xsltTransformContextPtr c; xmlDocPtr in, res; xsltDocumentPtr d; xsltSecurityPrefsPtr sec;
    xmlXPathObjectPtr o; xsltCompMatchPtr p; xmlNodePtr n; xmlNsPtr ns; int i; const char *par[] = {"p", "count(/)", "q", "count(.)", NULL};
    t_init(); xsltSetGenericErrorFunc(NULL, say); xmlSetGenericErrorFunc(NULL, say);
    t_put("hl_a.xml", "<!DOCTYPE a [<!ATTLIST a k CDATA 'def'>]>\n<a> <b/> </a>"); t_put("hl_bad.xml", "<a><b></a>");
    t_put("hl_xi.xml", "<a xmlns:xi='http://www.w3.org/2001/XInclude'><xi:include href='hl_a.xml'/></a>");
    st = t_style(XSL("<xsl:strip-space elements='a'/><xsl:key name='k' match='x' use='@i'/><xsl:param name='p'/><xsl:param name='q'/>"
        "<xsl:variable name='v' select='$p + 1'/><xsl:template match='/'><o p='{$p}' q='{$q}' n='{count(key(\"k\",\"1\"))}'/></xsl:template>"));
    in = t_doc("<r xmlns:n='u'><x i='1'/><x i='2'/><n:y/></r>", "in.xml"); c = xsltNewTransformContext(st, in);
    d = xsltLoadDocument(c, (xmlChar *)"hl_a.xml"); entry("load", d, c->docList);
    printf("again: %d\n", d == xsltLoadDocument(c, (xmlChar *)"hl_a.xml"));
    entry("missing", xsltLoadDocument(c, (xmlChar *)"hl_none.xml"), NULL);
    entry("broken", xsltLoadDocument(c, (xmlChar *)"hl_bad.xml"), NULL);
    entry("no xinclude", xsltLoadDocument(c, (xmlChar *)"hl_xi.xml"), c->docList);
    entry("style", d = xsltLoadStyleDocument(st, (xmlChar *)"hl_a.xml"), st->docList);
    printf("style again: %d\n", d == xsltLoadStyleDocument(st, (xmlChar *)"hl_a.xml"));
    sec = xsltNewSecurityPrefs(); xsltSetSecurityPrefs(sec, XSLT_SECPREF_READ_FILE, no); xsltSetCtxtSecurityPrefs(sec, c);
    entry("denied", xsltLoadDocument(c, (xmlChar *)"hl_a.xml"), NULL);
    xsltSetDefaultSecurityPrefs(sec); entry("style denied", xsltLoadStyleDocument(st, (xmlChar *)"hl_a.xml"), NULL);
    xsltSetDefaultSecurityPrefs(NULL); c->sec = NULL; xsltFreeSecurityPrefs(sec);
    xsltFreeTransformContext(c);
    c = xsltNewTransformContext(st, in); c->xinclude = 1; entry("xinclude", xsltLoadDocument(c, (xmlChar *)"hl_xi.xml"), c->docList);
    xsltFreeTransformContext(c);
    puts("-- parameters before a run"); c = xsltNewTransformContext(st, in);
    printf("evaluated: %d\n", xsltEvalUserParams(c, par));
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); t_show("run", res, st); xmlFreeDoc(res);
    puts("-- after the run"); n = xmlDocGetRootElement(in)->children;
    { xmlNodeSetPtr s = xsltGetKey(c, (xmlChar *)"k", NULL, (xmlChar *)"1"); printf("key: %d\n", s ? s->nodeNr : -1); }
    { xmlNodeSetPtr s = xsltGetKey(c, (xmlChar *)"k", NULL, (xmlChar *)"9"); printf("no such value: %d\n", s ? s->nodeNr : -1); }
    { xmlNodeSetPtr s = xsltGetKey(c, (xmlChar *)"none", NULL, (xmlChar *)"1"); printf("no such key: %d\n", s ? s->nodeNr : -1); }
    printf("same set: %d\n", xsltGetKey(c, (xmlChar *)"k", NULL, (xmlChar *)"1") == xsltGetKey(c, (xmlChar *)"k", NULL, (xmlChar *)"1"));
    c->xpathCtxt->node = n; c->node = n; c->inst = xmlDocGetRootElement(st->doc);
    o = eval(c, "count(key('k','2'))"); printf("key(): %g\n", o ? o->floatval : -1); xmlXPathFreeObject(o);
    o = eval(c, "format-number(1234.5,'#,##0.00')"); printf("format-number(): %s\n", o ? t_s(o->stringval) : "none"); xmlXPathFreeObject(o);
    o = eval(c, "count(document('hl_a.xml')/a/b)"); printf("document(): %g\n", o ? o->floatval : -1); xmlXPathFreeObject(o);
    { xmlChar *s = xsltEvalXPathString(c, xmlXPathCompile((xmlChar *)"concat($p,'|',$q,'|',$v)")); printf("variables: %s\n", t_s(s)); xmlFree(s); }
    puts("-- patterns");
    p = xsltCompilePattern((xmlChar *)"x|r|*|text()", in, xmlDocGetRootElement(in), st, NULL); printf("compiled: %d\n", p != NULL);
    printf("x: %d\n", xsltTestCompMatchList(c, n, p));
    { xmlNodePtr alone = xmlNewNode(NULL, (xmlChar *)"x"); printf("detached: %d\n", xsltTestCompMatchList(c, alone, p)); xmlFreeNode(alone); }
    { const char *all[] = {"/x", "x/y", "/x/y", "//y", "n:z", "@a"}; xmlNodePtr top = xmlNewNode(NULL, (xmlChar *)"x"), y = xmlNewChild(top, NULL, (xmlChar *)"y", NULL);
      xmlNodePtr z = xmlNewNode(NULL, (xmlChar *)"z"); xmlAttrPtr a = xmlNewProp(top, (xmlChar *)"a", (xmlChar *)"1"); xmlSetNs(z, xmlNewNs(top, (xmlChar *)"w", (xmlChar *)"n")); xmlAddChild(top, z);
      for (i = 0; i < 6; i++) { xsltCompMatchPtr q = xsltCompilePattern((xmlChar *)all[i], NULL, z, st, NULL);
          printf("detached %s: %d %d %d %d\n", all[i], xsltTestCompMatchList(c, top, q), xsltTestCompMatchList(c, y, q), xsltTestCompMatchList(c, z, q), xsltTestCompMatchList(c, (xmlNodePtr)a, q)); xsltFreeCompMatchList(q); }
      xmlFreeNode(top); }
    ns = xmlDocGetRootElement(in)->nsDef; printf("namespace: %d\n", xsltTestCompMatchList(c, (xmlNodePtr)ns, p)); xsltFreeCompMatchList(p);
    p = xsltCompilePattern((xmlChar *)"x", in, NULL, st, NULL); printf("no element: %d\n", p != NULL); xsltFreeCompMatchList(p);
    p = xsltCompilePattern((xmlChar *)"*", in, NULL, st, NULL); printf("no element, star: %d\n", p != NULL); xsltFreeCompMatchList(p);
    xsltFreeTransformContext(c);
    puts("-- a variable that failed"); xsltFreeStylesheet(st);
    st = t_style(XSL("<xsl:variable name='bad' select='nofunc()'/><xsl:variable name='good' select='7'/><xsl:template match='/'><o/></xsl:template>"));
    c = xsltNewTransformContext(st, in); res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); printf("result: %d\n", res != NULL);
    for (i = 0; i < 2; i++) { o = xsltVariableLookup(c, (xmlChar *)"bad", NULL); printf("bad: %d\n", o != NULL); xmlXPathFreeObject(o); }
    o = xsltVariableLookup(c, (xmlChar *)"good", NULL); printf("good: %g\n", o ? o->floatval : -1); xmlXPathFreeObject(o);
    p = xsltCompilePattern((xmlChar *)"x", in, xmlDocGetRootElement(in), st, NULL); printf("x: %d\n", xsltTestCompMatchList(c, n, p)); xsltFreeCompMatchList(p);
    xsltFreeTransformContext(c); xmlFreeDoc(in); xsltFreeStylesheet(st);
    remove("hl_a.xml"); remove("hl_bad.xml"); remove("hl_xi.xml");
    return t_done();
}
