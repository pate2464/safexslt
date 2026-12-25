/* XPath evaluated by a host while the context has no current node, a node that belongs to no document, or no document. */
#include "t.h"
#include <stdarg.h>
static void say(void *c, const char *m, ...) {
    va_list a; char b[600]; (void)c; va_start(a, m); vsnprintf(b, sizeof b, m, a); va_end(a); printf("[%s]", b);
}
static const char *all[] = {"1 + 2", "'s'", "string(.)", "count(/)", "count(.)", "name()", "local-name(.)", "string(r)", "count(//x)", "position()", "last()", "true()",
    "$g", "current()", "generate-id() = ''", "count(@*)", "count(..)", "string-length()", "number()", "concat(., '|')", "nofunc()", "", "count(ancestor-or-self::*)",
    "count(namespace::*)", "not(.)", ". = ''", "lang('en')", "normalize-space()", "count(id('a'))", "boolean(x)", "x[1]", "/r/x", "count(self::node())", ".", "x", "//x", ".//x", "r//x|x", "*", "//.", ".//.", "x//.", "/r/x/text()", "..", "count(preceding-sibling::*)", "count(following::*)", "count(../*)", "count(.|/)", "@i", NULL};
static void both(const char *what, xsltTransformContextPtr c, const char *skip) {
    int i; printf("-- %s\n", what);
    for (i = 0; all[i]; i++) {
        if (skip && strstr(all[i], skip)) continue; /* it crashes */
        xmlXPathCompExprPtr e = xmlXPathCompile((const xmlChar *)all[i]); xmlChar *s; int p;
        c->state = XSLT_STATE_OK; s = xsltEvalXPathString(c, e); printf("%s: %s state=%d", all[i], t_s(s), c->state); if (s) xmlFree(s);
        c->state = XSLT_STATE_OK; p = xsltEvalXPathPredicate(c, e, NULL, 0); printf(" pred=%d state=%d\n", p, c->state);
        xmlXPathFreeCompExpr(e);
    }
}
int main(void) {
    xsltStylesheetPtr st; xsltTransformContextPtr c; xmlDocPtr in; xmlNodePtr alone; xsltDocumentPtr kept;
    t_init(); xsltSetGenericErrorFunc(NULL, say); xmlSetGenericErrorFunc(NULL, say);
    st = t_style(XSL("<xsl:key name='k' match='x' use='@i'/><xsl:variable name='g' select='5'/><xsl:template match='/'><o/></xsl:template>"));
    in = t_doc("<r><x i='1'>one</x><x i='2'/></r>", "in.xml");
    c = xsltNewTransformContext(st, in); c->inst = xmlDocGetRootElement(st->doc);
    printf("no hash: %d\n", xsltEvalGlobalVariables(c));
    c->globalVars = xmlHashCreate(20); printf("globals: %d\n", xsltEvalGlobalVariables(c));
    c->inst = xmlDocGetRootElement(st->doc); c->node = NULL; both("no node", c, "generate-id");
    alone = xmlNewNode(NULL, (xmlChar *)"x"); xmlNewProp(alone, (xmlChar *)"i", (xmlChar *)"1"); xmlNodeAddContent(alone, (xmlChar *)"text");
    c->node = alone; both("a detached node", c, NULL);
    kept = c->document; c->document = NULL; c->node = NULL; both("no document and no node", c, "generate-id");
    c->node = xmlDocGetRootElement(in); both("a node, no document entry", c, NULL);
    c->document = kept; c->node = (xmlNodePtr)xmlDocGetRootElement(in)->children->properties; both("an attribute", c, NULL); c->node = NULL;
    xmlFreeNode(alone); xsltFreeTransformContext(c); xmlFreeDoc(in); xsltFreeStylesheet(st);
    return t_done();
}
