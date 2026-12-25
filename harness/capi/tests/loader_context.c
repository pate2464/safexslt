/* What a loader of the host gets to see: the run's context, the importing stylesheet and its document, the library's own
 * loader to fall back on, and afterwards its own documents as context nodes and arguments (lxml's resolvers use all of it). */
#include "t.h"
static xsltDocLoaderFunc own; /* taken before anything is set, as lxml does when it is imported */
static char notes[20][60]; static int nnotes;
static xmlDocPtr last;
static const char *note(const void *p) { return p ? (const char *)p : "none"; }
static xmlDocPtr load(const xmlChar *uri, xmlDictPtr dict, int opt, void *c, xsltLoadType t) {
    const char *u = (const char *)uri, *mem = NULL; xmlDocPtr d;
    printf("load %s type=%d opt=%d", u, t, opt);
    if (t == XSLT_LOAD_DOCUMENT) {
        xsltTransformContextPtr x = c; printf(" private=%s dict=%d", note(x->_private), dict && dict == x->dict);
    } else if (t == XSLT_LOAD_STYLESHEET) {
        xsltStylesheetPtr s = c; printf(" from=%s private=%s dict=%d", t_s(s->doc->URL), note(s->doc->_private), dict && dict == s->dict);
    } else printf(" ctxt=%d dict=%d", c != NULL, dict != NULL);
    printf("\n");
    if (strstr(u, "mem.xsl")) mem = XSL("<xsl:include href='lc_inc.xsl'/><xsl:template match='m'><mem/></xsl:template>");
    if (strstr(u, "mem.xml")) mem = "<a>\n <b>B<c/>C</b>\n <b k='v'/></a>";
    if (strstr(u, "empty.xml")) return xmlNewDoc(BAD_CAST "1.0");
    d = mem ? xmlReadMemory(mem, (int)strlen(mem), u, NULL, opt) : own(uri, dict, opt, c, t);
    printf("  %s\n", d ? "loaded" : "nothing");
    if (d && t == XSLT_LOAD_STYLESHEET) { snprintf(notes[nnotes], 60, "note%d", nnotes); d->_private = notes[nnotes++]; }
    if (d && t == XSLT_LOAD_DOCUMENT) last = d;
    return d;
}
static int count(xmlNodePtr n) { int i = 0; for (n = n->children; n; n = n->next) i++; return i; }
static void fn_where(xmlXPathParserContextPtr p, int nargs) {
    xmlNodePtr n = p->context->node; xmlChar *text = xmlNodeGetContent(n); (void)nargs;
    printf("[%s own=%d doc=%d siblings=%d line=%ld url=%s text=%s]\n", t_s(n->name), n->doc == last, p->context->doc == last,
        count(n->parent), xmlGetLineNo(n), t_s(n->doc->URL), t_s(text));
    xmlFree(text); valuePush(p, xmlXPathNewNodeSet(n->next));
}
static void fn_arg(xmlXPathParserContextPtr p, int nargs) {
    xmlXPathObjectPtr o = valuePop(p); xmlNodeSetPtr s = o->nodesetval; int i; (void)nargs;
    for (i = 0; s && i < s->nodeNr; i++) printf("<%s own=%d>", t_s(s->nodeTab[i]->name), s->nodeTab[i]->doc == last);
    printf("\n"); valuePush(p, o);
}
static void el_node(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    int n = 0; xsltDocumentPtr d; (void)inst; (void)comp; for (d = c->docList; d; d = d->next) n += d->doc == last;
    printf("(%s own=%d listed=%d)\n", node ? t_s(node->name) : "null", node && node->doc == last, n);
    xsltApplyOneTemplate(c, node, inst->children, NULL, NULL);
}
static void run(const char *label, xsltStylesheetPtr st, xmlDocPtr in) {
    xsltTransformContextPtr c; xmlDocPtr res;
    if (!st) { printf("%s: no stylesheet\n", label); return; }
    c = xsltNewTransformContext(st, in); c->_private = (void *)"mine";
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c);
    t_show(label, res, st); if (res) xmlFreeDoc(res); xsltFreeTransformContext(c); xsltFreeStylesheet(st);
}
#define SHEET(top, body) "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' extension-element-prefixes='e'>" top \
    "<xsl:output omit-xml-declaration='yes'/><xsl:template match='/'><o>" body "</o></xsl:template><xsl:template match='b'><B><xsl:copy-of select='e:where()'/></B></xsl:template></xsl:stylesheet>"
int main(void) {
    xmlDocPtr in, d; xsltStylesheetPtr st;
    t_init(); own = xsltDocDefaultLoader; xsltSetGenericErrorFunc(NULL, t_quiet); xmlSetGenericErrorFunc(NULL, t_quiet);
    xsltRegisterExtModuleFunction(BAD_CAST "where", BAD_CAST "urn:e", fn_where);
    xsltRegisterExtModuleFunction(BAD_CAST "arg", BAD_CAST "urn:e", fn_arg);
    xsltRegisterExtModuleElement(BAD_CAST "node", BAD_CAST "urn:e", NULL, (xsltTransformFunction)el_node);
    t_put("lc_inc.xsl", XSL("<xsl:template match='i'><inc/></xsl:template>"));
    t_put("lc_file.xsl", XSL("<xsl:import href='mem.xsl'/><xsl:template match='f'><file/></xsl:template>"));
    t_put("lc_file.xml", "<!DOCTYPE a [<!ENTITY e 'ent'><!ATTLIST b id ID #IMPLIED d CDATA 'def'>]>\n<a>\n <b id='x'>&e;</b>\n <b/>\n</a>");
    t_put("lc_bad.xml", "<a><b></a>");
    in = t_doc("<r><i/><m/><f/></r>", "in.xml"); xsltSetLoaderFunc(load); printf("own: %d\n", own != NULL && own != load);
    run("imports", t_style(SHEET("<xsl:import href='lc_file.xsl'/><xsl:include href='mem.xsl'/>", "<xsl:apply-templates select='r/*'/>")), in);
    d = t_doc(SHEET("<xsl:import href='mem.xsl'/>", "<xsl:apply-templates select='r/*'/>"), "noted.xsl"); d->_private = (void *)"principal";
    run("noted", xsltParseStylesheetDoc(d), in);
    run("missing import", t_style(SHEET("<xsl:import href='lc_gone.xsl'/>", "")), in);
    run("from memory", t_style(SHEET("", "<xsl:apply-templates select='document(\"mem.xml\")//b'/>")), in);
    run("stripped", t_style(SHEET("<xsl:strip-space elements='a'/>", "<xsl:apply-templates select='document(\"mem.xml\")//b'/>")), in);
    run("from a file", t_style(SHEET("", "<xsl:apply-templates select='document(\"lc_file.xml\")//b'/><xsl:copy-of select='document(\"lc_file.xml\")'/>"
        "<xsl:for-each select='document(\"lc_file.xml\")'><i><xsl:value-of select='name(id(\"x\"))'/></i></xsl:for-each>")), in);
    run("file stripped", t_style(SHEET("<xsl:strip-space elements='*'/>", "<xsl:apply-templates select='document(\"lc_file.xml\")//b'/>")), in);
    run("not there", t_style(SHEET("", "<xsl:value-of select='count(document(\"lc_gone.xml\"))'/><xsl:value-of select='count(document(\"lc_bad.xml\"))'/>")), in);
    run("empty", t_style(SHEET("", "<xsl:copy-of select='document(\"empty.xml\")'/>")), in);
    run("argument", t_style(SHEET("", "<xsl:copy-of select='e:arg(document(\"mem.xml\")//*)[2]'/><xsl:for-each select='document(\"mem.xml\")//c'><e:node><n/></e:node></xsl:for-each>")), in);
    st = xsltParseStylesheetFile(BAD_CAST "lc_file.xsl"); run("a file", st, in);
    st = xsltParseStylesheetFile(BAD_CAST "lc_gone.xsl"); printf("no file: %d\n", st != NULL);
    xsltSetLoaderFunc(NULL); printf("reset: %d\n", xsltDocDefaultLoader == own);
    last = NULL; /* freed long ago: a new document may get its address */
    run("own loader", t_style(SHEET("<xsl:import href='lc_inc.xsl'/>", "<xsl:apply-templates select='document(\"lc_file.xml\")//b'/>")), in);
    d = own(BAD_CAST "lc_file.xml", NULL, XSLT_PARSE_OPTIONS, NULL, XSLT_LOAD_START);
    printf("called: %s root=%s dict=%d\n", d ? t_s(d->URL) : "null", d ? t_s(xmlDocGetRootElement(d)->name) : "null", d && d->dict); if (d) xmlFreeDoc(d);
    xmlFreeDoc(in); remove("lc_inc.xsl"); remove("lc_file.xsl"); remove("lc_file.xml"); remove("lc_bad.xml");
    return t_done();
}
