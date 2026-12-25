/* Result tree fragments made by extension code: create, register, return, give back, and who frees them. */
#include "t.h"
static xsltTransformContextPtr C(xmlXPathParserContextPtr p) { return xsltXPathGetTransformContext(p); }
static xmlDocPtr make(xsltTransformContextPtr c, const char *name, const char *text) {
    xmlDocPtr d = xsltCreateRVT(c); xmlNodePtr n;
    if (!d) return NULL;
    n = xmlNewDocNode(d, NULL, BAD_CAST name, BAD_CAST text); xmlAddChild((xmlNodePtr)d, n);
    return d;
}
static void show(xsltTransformContextPtr c, const char *label, xmlDocPtr d) {
    if (!d) { printf("%s: none\n", label); return; }
    printf("%s: type=%d name=[%s] dict=%d self=%d parent=%d next=%d prev=%d\n", label, d->type, d->name ? d->name : "null",
        d->dict == c->dict, d->doc == d, d->parent != NULL, d->next != NULL, d->prev != NULL);
}
static void fn_make(xmlXPathParserContextPtr p, int nargs) { /* make(how, name) */
    xmlChar *name = xmlXPathPopString(p); int how = (int)xmlXPathPopNumber(p), rc; xsltTransformContextPtr c = C(p); xmlDocPtr d; (void)nargs;
    d = make(c, (char *)name, "text"); show(c, "made", d);
    rc = !d ? -9 : how == 0 ? xsltRegisterLocalRVT(c, d) : how == 1 ? xsltRegisterTmpRVT(c, d) : xsltRegisterPersistRVT(c, d);
    printf("register %d: rc=%d flag=%d\n", how, rc, d ? d->compression : -9);
    valuePush(p, d ? xmlXPathNewNodeSet(d->children) : xmlXPathNewCString("none")); xmlFree(name);
}
static void fn_tree(xmlXPathParserContextPtr p, int nargs) { /* the fragment itself, as a tree value */
    xsltTransformContextPtr c = C(p); xmlDocPtr d = make(c, "t", "tree"); xmlXPathObjectPtr o; (void)nargs;
    if (d) { xmlAddChild((xmlNodePtr)d, xmlNewDocText(d, BAD_CAST " tail")); xsltRegisterLocalRVT(c, d); }
    o = d ? xmlXPathNewNodeSet((xmlNodePtr)d) : xmlXPathNewCString("none"); if (d) o->type = XPATH_XSLT_TREE; /* as xsl:variable does it */
    valuePush(p, o);
}
static void fn_reuse(xmlXPathParserContextPtr p, int nargs) {
    xsltTransformContextPtr c = C(p); xmlDocPtr a = make(c, "a", "1"), b; xmlXPathObjectPtr o; (void)nargs;
    if (!a) { valuePush(p, xmlXPathNewCString("none")); return; }
    xsltReleaseRVT(c, a); b = xsltCreateRVT(c); show(c, "again", b);
    printf("same=%d empty=%d\n", a == b, b->children == NULL);
    xmlAddChild((xmlNodePtr)b, xmlNewDocNode(b, NULL, BAD_CAST "b", NULL)); xsltRegisterLocalRVT(c, b);
    o = xmlXPathNewNodeSet(b->children);
    printf("flag result: %d", xsltFlagRVTs(c, o, XSLT_RVT_FUNC_RESULT)); printf(" %d", b->compression);
    printf(" local: %d", xsltFlagRVTs(c, o, XSLT_RVT_LOCAL)); printf(" %d\n", b->compression);
    xmlXPathFreeObject(o); o = xmlXPathNewNodeSet(c->node);
    printf("a node of the input: %d\n", xsltFlagRVTs(c, o, XSLT_RVT_FUNC_RESULT)); xmlXPathFreeObject(o);
    o = xmlXPathNewFloat(1); printf("a number: %d null: %d %d\n", xsltFlagRVTs(c, o, XSLT_RVT_LOCAL), xsltFlagRVTs(c, NULL, 1), xsltFlagRVTs(NULL, o, 1));
    printf("result: %d %d\n", xsltExtensionInstructionResultRegister(c, o), xsltExtensionInstructionResultFinalize(c));
    xmlXPathFreeObject(o); valuePush(p, xmlXPathNewCString("done"));
}
static void fn_many(xmlXPathParserContextPtr p, int nargs) { /* more than the 40 that are kept for later */
    xsltTransformContextPtr c = C(p); xmlDocPtr d[60]; int i, n = 0; (void)nargs;
    for (i = 0; i < 60; i++) d[i] = make(c, "m", "x");
    for (i = 0; i < 60; i++) if (d[i]) { n++; xsltReleaseRVT(c, d[i]); }
    valuePush(p, xmlXPathNewFloat(n));
}
int main(void) {
    static const char *names[] = {"make", "tree", "reuse", "many"}; static const xmlXPathFunction fns[] = {fn_make, fn_tree, fn_reuse, fn_many};
    xmlDocPtr in, res, d; xsltStylesheetPtr st; xsltTransformContextPtr c; int i;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet); xmlSetGenericErrorFunc(NULL, t_quiet);
    for (i = 0; i < 4; i++) xsltRegisterExtModuleFunction(BAD_CAST names[i], BAD_CAST "urn:f", fns[i]);
    in = t_doc("<r><i>1</i><i>2</i><i>3</i></r>", "in.xml");
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:f='urn:f' exclude-result-prefixes='f'>"
        "<xsl:output omit-xml-declaration='yes' indent='yes'/><xsl:variable name='g' select='f:make(2, \"global\")'/><xsl:template match='/'><o>"
        "<l><xsl:copy-of select='f:make(0, \"local\")'/></l><t><xsl:copy-of select='f:make(1, \"tmp\")'/></t><p><xsl:value-of select='f:make(2, \"persist\")'/></p>"
        "<xsl:variable name='v' select='f:make(0, \"var\")'/><xsl:for-each select='r/i'><v><xsl:value-of select='.'/><xsl:copy-of select='$v'/></v></xsl:for-each>"
        "<w><xsl:for-each select='f:make(0, \"loop\")'><xsl:value-of select='concat(name(), count(..), .)'/></xsl:for-each></w>"
        "<tree><xsl:copy-of select='f:tree()'/><xsl:value-of select='f:tree()'/></tree>"
        "<r><xsl:value-of select='f:reuse()'/></r><m><xsl:value-of select='f:many()'/></m><g><xsl:copy-of select='$g'/><xsl:copy-of select='$g'/></g></o></xsl:template></xsl:stylesheet>");
    res = xsltApplyStylesheet(st, in, NULL); t_show("run", res, st); if (res) xmlFreeDoc(res);
    printf("null: %d %d %d %d %d\n", xsltCreateRVT(NULL) != NULL, xsltRegisterLocalRVT(NULL, in), xsltRegisterTmpRVT(NULL, in), xsltRegisterPersistRVT(NULL, in), xsltFlagRVTs(NULL, NULL, 0));
    c = xsltNewTransformContext(st, in); /* outside of a run: the context frees them */
    printf("null: %d %d %d\n", xsltRegisterLocalRVT(c, NULL), xsltRegisterTmpRVT(c, NULL), xsltRegisterPersistRVT(c, NULL));
    for (i = 0; i < 3; i++) { xsltRegisterLocalRVT(c, make(c, "l", "1")); xsltRegisterTmpRVT(c, make(c, "t", "2")); xsltRegisterPersistRVT(c, make(c, "p", "3")); }
    printf("lists: %d %d %d\n", c->localRVT && c->localRVT->next, c->tmpRVT && c->tmpRVT->next, c->persistRVT && c->persistRVT->next);
    xsltFreeRVTs(c); printf("freed: %d %d %d\n", !c->localRVT, !c->tmpRVT, !c->persistRVT); xsltFreeRVTs(NULL);
    xsltRegisterLocalRVT(c, make(c, "l", "1")); xsltReleaseRVT(c, make(c, "x", "1")); xsltReleaseRVT(c, NULL);
    d = make(c, "x", "1"); xsltReleaseRVT(NULL, d);
    xsltFreeTransformContext(c); xsltFreeStylesheet(st); xmlFreeDoc(in);
    return t_done();
}
