/* Result tree fragments that are read after the scope is over in which they were made: by a function, a variable or a func:function. */
#include "t.h"
#include <libexslt/exslt.h>
static xmlNodePtr kept[8]; static int nkept;
static void fn_make(xmlXPathParserContextPtr p, int nargs) { /* make(name): one element of a new fragment */
    xmlChar *name = xmlXPathPopString(p); xsltTransformContextPtr c = xsltXPathGetTransformContext(p); xmlDocPtr d = xsltCreateRVT(c); (void)nargs;
    xmlAddChild((xmlNodePtr)d, xmlNewDocNode(d, NULL, name, BAD_CAST "made")); xsltRegisterLocalRVT(c, d);
    valuePush(p, xmlXPathNewNodeSet(d->children)); xmlFree(name);
}
static void fn_see(xmlXPathParserContextPtr p, int nargs) { /* see(label, nodes): print them and give them back */
    xmlXPathObjectPtr o = valuePop(p); xmlChar *label = xmlXPathPopString(p); int i; (void)nargs;
    printf("%s:", label);
    for (i = 0; o->nodesetval && i < o->nodesetval->nodeNr; i++) {
        xmlNodePtr n = o->nodesetval->nodeTab[i]; xmlChar *s = xmlNodeGetContent(n);
        printf(" %d %s [%s] root=%d", n->type, n->name ? (const char *)n->name : "-", s, n->doc && n->parent == (xmlNodePtr)n->doc); xmlFree(s);
    }
    printf("\n"); xmlFree(label); valuePush(p, o);
}
static void fn_keep(xmlXPathParserContextPtr p, int nargs) { /* keep(nodes): remember a node of a variable that lives on */
    xmlXPathObjectPtr o = valuePop(p); (void)nargs;
    if (o->nodesetval && o->nodesetval->nodeNr && nkept < 8) kept[nkept++] = o->nodesetval->nodeTab[0];
    xmlXPathFreeObject(o); valuePush(p, xmlXPathNewFloat(nkept));
}
static void fn_same(xmlXPathParserContextPtr p, int nargs) { /* same(nodes): is it the node that keep saw first? */
    xmlXPathObjectPtr o = valuePop(p); (void)nargs;
    valuePush(p, xmlXPathNewBoolean(nkept && o->nodesetval && o->nodesetval->nodeNr && o->nodesetval->nodeTab[0] == kept[0])); xmlXPathFreeObject(o);
}
int main(void) {
    static const char *names[] = {"make", "see", "keep", "same"}; static const xmlXPathFunction fns[] = {fn_make, fn_see, fn_keep, fn_same};
    xmlDocPtr in, res; xsltStylesheetPtr st; int i;
    t_init(); exsltRegisterAll();
    for (i = 0; i < 4; i++) xsltRegisterExtModuleFunction(BAD_CAST names[i], BAD_CAST "urn:f", fns[i]);
    in = t_doc("<r><i>1</i><i>2</i></r>", "in.xml");
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:f='urn:f' xmlns:x='urn:x'"
        " xmlns:func='http://exslt.org/functions' xmlns:exsl='http://exslt.org/common' extension-element-prefixes='func exsl' exclude-result-prefixes='f x'>"
        "<xsl:output omit-xml-declaration='yes' indent='yes'/>"
        "<func:function name='x:content'><func:result><a>content</a><b/></func:result></func:function>"
        "<func:function name='x:variable'><xsl:variable name='v'><c>variable</c></xsl:variable><func:result select='exsl:node-set($v)/*'/></func:function>"
        "<func:function name='x:made'><xsl:variable name='v' select='f:make(\"d\")'/><func:result select='$v'/></func:function>"
        "<func:function name='x:deep'><xsl:param name='n'/><xsl:choose><xsl:when test='$n = 0'><func:result select='x:made()'/></xsl:when>"
        "<xsl:otherwise><xsl:variable name='w' select='x:deep($n - 1)'/><func:result select='$w'/></xsl:otherwise></xsl:choose></func:function>"
        "<xsl:template name='t'><xsl:param name='p' select='x:variable()'/><xsl:copy-of select='f:see(\"param\", $p)'/></xsl:template>"
        "<xsl:template match='/'><o>"
        "<xsl:variable name='one' select='x:content()'/><xsl:variable name='two' select='x:variable()'/><xsl:variable name='three' select='x:made()'/>"
        "<xsl:variable name='four' select='x:deep(3)'/><xsl:variable name='five'><e><xsl:copy-of select='x:variable()'/></e></xsl:variable>"
        "<xsl:variable name='five-nodes' select='exsl:node-set($five)/*'/><k><xsl:value-of select='f:keep($five-nodes)'/></k>"
        "<xsl:for-each select='r/i'><xsl:variable name='inner' select='f:make(concat(\"n\", .))'/><i><xsl:copy-of select='f:see(\"inner\", $inner)'/></i></xsl:for-each>"
        "<xsl:for-each select='r/i'><xsl:variable name='tree'><q><xsl:value-of select='.'/></q></xsl:variable>"
        "<xsl:copy-of select='f:see(\"tree\", exsl:node-set($tree)/q)'/></xsl:for-each>"
        "<xsl:call-template name='t'/><xsl:call-template name='t'><xsl:with-param name='p' select='x:deep(1)'/></xsl:call-template>"
        "<xsl:copy-of select='f:see(\"content\", exsl:node-set($one)/*)'/><xsl:copy-of select='f:see(\"variable\", $two)'/>"
        "<xsl:copy-of select='f:see(\"made\", $three)'/><xsl:copy-of select='f:see(\"deep\", $four)'/>"
        "<xsl:copy-of select='f:see(\"both\", $two | $three)[1]'/><s><xsl:value-of select='f:same($five-nodes)'/> <xsl:value-of select='f:same($two)'/></s>"
        "</o></xsl:template></xsl:stylesheet>");
    for (i = 0; i < 2; i++) { nkept = 0; res = xsltApplyStylesheet(st, in, NULL); t_show("run", res, st); if (res) xmlFreeDoc(res); }
    xsltFreeStylesheet(st); xmlFreeDoc(in);
    return t_done();
}
