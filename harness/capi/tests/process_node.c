/* xsltProcessOneNode called from an extension element: nodes of the stylesheet, the input and a document of the host. */
#include "t.h"
static xmlDocPtr input, other, sheet;
static const char *where(xmlDocPtr d) { return d == input ? "input" : d == other ? "other" : d == sheet ? "sheet" : "?"; }
static void show(const char *label, xmlNodePtr parent) {
    xmlNodePtr n; printf("%s:", label);
    for (n = parent->children; n; n = n->next) {
        xmlBufferPtr b = xmlBufferCreate(); xmlNodeDump(b, parent->doc, n, 0, 0); printf(" {%s}", (const char *)xmlBufferContent(b)); xmlBufferFree(b);
    }
    printf("\n");
}
/* Process one node below a temporary parent, the way a language binding collects results. */
static void collect(xsltTransformContextPtr c, const char *label, xmlNodePtr n) {
    xmlNodePtr old = c->insert, fake = xmlNewDocNode(c->output, NULL, BAD_CAST "fake", NULL);
    c->insert = fake; xsltProcessOneNode(c, n, NULL); c->insert = old;
    show(label, fake); xmlFreeNode(fake);
}
static void el_each(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    xmlNodePtr n; (void)comp;
    for (n = inst->children; n; n = n->next) collect(c, n->type == XML_ELEMENT_NODE ? (const char *)n->name : "text", n);
    collect(c, "child", node->children); collect(c, "last", node->last);
    collect(c, "other", xmlDocGetRootElement(other)); collect(c, "other again", xmlDocGetRootElement(other)->children);
}
static void el_here(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    (void)comp; printf("here at %s in %s\n", (const char *)node->name, where(node->doc));
    xsltProcessOneNode(c, inst->children, NULL);
}
static void el_loop(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    (void)node; (void)comp; xsltProcessOneNode(c, inst->children, NULL); printf("back, state %d\n", c->state);
}
static void fn_doc(xmlXPathParserContextPtr p, int nargs) {
    (void)nargs; xmlXPathReturnString(p, xmlStrdup(BAD_CAST where(p->context->node->doc)));
}
static void run(const char *label, xsltStylesheetPtr st) {
    xmlDocPtr res; sheet = st->doc; res = xsltApplyStylesheet(st, input, NULL);
    t_show(label, res, st); if (res) xmlFreeDoc(res);
}
#define SHEET(body) "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' extension-element-prefixes='e'><xsl:template match='/r'>" body "</xsl:template>" \
    "<xsl:template match='x'><X n='{@n}'><xsl:apply-templates/></X></xsl:template><xsl:template match='y'>why</xsl:template>" \
    "<xsl:template match='y2'><xsl:text>   </xsl:text></xsl:template><xsl:template match='k'><K p='{name(..)}' c='{count(../*)}' d='{e:doc()}'/></xsl:template>" \
    "<xsl:template match='deep'><e:here><y/></e:here></xsl:template>" \
    "<xsl:template match='loop'><xsl:apply-templates select='.'/></xsl:template></xsl:stylesheet>"
int main(void) {
    xsltStylesheetPtr st;
    t_init(); xmlSetGenericErrorFunc(NULL, t_quiet); xsltSetGenericErrorFunc(NULL, t_quiet);
    input = t_doc("<r><k/><x n='in'>t</x></r>", "in.xml"); other = t_doc("<x n='o'><k/><deep/>end</x>", "other.xml");
    xsltRegisterExtModuleElement(BAD_CAST "each", BAD_CAST "urn:e", NULL, (xsltTransformFunction)el_each);
    xsltRegisterExtModuleElement(BAD_CAST "here", BAD_CAST "urn:e", NULL, (xsltTransformFunction)el_here);
    xsltRegisterExtModuleElement(BAD_CAST "loop", BAD_CAST "urn:e", NULL, (xsltTransformFunction)el_loop);
    xsltRegisterExtModuleFunction(BAD_CAST "doc", BAD_CAST "urn:e", fn_doc);
    st = t_style(SHEET("<o><e:each><x n='1'>a<y/></x><y/><y2/><y/><k/><none>in<x n='2'/></none>tail<deep/></e:each></o>")); run("collect", st); xsltFreeStylesheet(st);
    st = t_style(SHEET("<o a='1'><e:here><x n='3'>z<k/></x></e:here><after><xsl:value-of select='name()'/></after></o>")); run("in place", st); xsltFreeStylesheet(st);
    st = t_style(SHEET("<o><e:loop><loop/></e:loop></o>")); run("endless", st); xsltFreeStylesheet(st);
    xmlFreeDoc(input); xmlFreeDoc(other);
    return t_done();
}
