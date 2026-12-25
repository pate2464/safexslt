/* Extension code that runs while the stylesheet builds a variable, an attribute, a function's result or a second document. */
#include "t.h"
#include <libexslt/exslt.h>
static int calls;
static void el_put(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    xmlNodePtr old = c->insert, w; xmlChar num[20]; (void)comp;
    xmlStrPrintf(num, 20, "%d", ++calls);
    printf("[%d %s %d]", calls, old->type == XML_ELEMENT_NODE ? (const char *)old->name : "-", old->last != NULL);
    w = xmlNewChild(old, NULL, BAD_CAST "put", NULL); xmlNewProp(w, BAD_CAST "n", num);
    c->insert = w; xsltApplyOneTemplate(c, node, inst->children, NULL, NULL); c->insert = old;
}
static void el_proc(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    (void)inst; (void)comp; xsltProcessOneNode(c, node->children, NULL);
}
static void el_text(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    (void)node; (void)inst; (void)comp; xmlAddChild(c->insert, xmlNewDocText(c->output, BAD_CAST "T"));
}
static void el_clear(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    (void)node; (void)inst; (void)comp; while (c->insert->children) { xmlNodePtr n = c->insert->children; xmlUnlinkNode(n); xmlFreeNode(n); }
}
static void fn_mark(xmlXPathParserContextPtr p, int nargs) {
    xsltTransformContextPtr c = xsltXPathGetTransformContext(p); xmlChar *s = xmlXPathPopString(p); (void)nargs;
    xmlNewChild(c->insert, NULL, BAD_CAST "mark", s); xmlXPathReturnString(p, s);
}
int main(void) {
    static const char *const bodies[] = {
        "<o><xsl:variable name='v'><a/><e:put>in</e:put><b/></xsl:variable>[<xsl:copy-of select='$v'/>|<xsl:value-of select='$v'/>]</o>",
        "<o><e:put/><xsl:variable name='v'><p x='1'>t<e:put><q><e:put/></q></e:put>u</p></xsl:variable><e:put><xsl:copy-of select='$v'/></e:put></o>",
        "<o><xsl:variable name='v'><i><xsl:variable name='w'><j/><e:put>w</e:put></xsl:variable><xsl:copy-of select='$w'/><e:put>v</e:put></i></xsl:variable><xsl:copy-of select='$v'/></o>",
        "<o><xsl:variable name='v'><e:put><xsl:variable name='w'><e:put><k/></e:put></xsl:variable><xsl:copy-of select='$w'/>after</e:put>end</xsl:variable><xsl:copy-of select='$v'/></o>",
        "<o><xsl:attribute name='a'>x<e:text/>y</xsl:attribute><xsl:comment>c<e:text/>d</xsl:comment><xsl:element name='z'>1<e:text/>2</xsl:element></o>",
        "<o><xsl:variable name='v'>one<e:clear/>two<z/><e:clear/></xsl:variable><xsl:copy-of select='$v'/><xsl:value-of select='string-length($v)'/></o>",
        "<o><xsl:variable name='v'><e:proc/><m n='{e:mark(\"f\")}'/><xsl:value-of select='e:mark(\"g\")'/></xsl:variable><xsl:copy-of select='$v'/></o>",
        "<o><xsl:copy-of select='$g'/><xsl:value-of select='$h'/></o>",
        "<o><xsl:copy-of select='my:f(2)'/><xsl:value-of select='my:f(1)'/></o>",
        "<o><xsl:variable name='v'><xsl:copy-of select='my:f(2)'/><e:put/></xsl:variable><xsl:copy-of select='$v'/></o>",
        "<o><xsl:call-template name='t'><xsl:with-param name='p'><e:put>par</e:put></xsl:with-param></xsl:call-template></o>",
        "<o><exsl:document href='variable_insert.tmp' omit-xml-declaration='yes'><d>1<e:put>two</e:put><e:text/>3</d></exsl:document><e:put/></o>",
        "<o><xsl:for-each select='//i'><xsl:sort select='.' order='descending'/><xsl:variable name='v'><xsl:value-of select='.'/><e:put><xsl:value-of select='.'/></e:put></xsl:variable><xsl:copy-of select='$v'/></xsl:for-each></o>" };
    xmlDocPtr in; size_t i;
    t_init(); exsltRegisterAll(); xmlSetGenericErrorFunc(NULL, t_quiet); xsltSetGenericErrorFunc(NULL, t_quiet);
    in = t_doc("<r><i>1</i><i>2</i></r>", "in.xml");
    xsltRegisterExtModuleElement(BAD_CAST "put", BAD_CAST "urn:e", NULL, (xsltTransformFunction)el_put);
    xsltRegisterExtModuleElement(BAD_CAST "proc", BAD_CAST "urn:e", NULL, (xsltTransformFunction)el_proc);
    xsltRegisterExtModuleElement(BAD_CAST "text", BAD_CAST "urn:e", NULL, (xsltTransformFunction)el_text);
    xsltRegisterExtModuleElement(BAD_CAST "clear", BAD_CAST "urn:e", NULL, (xsltTransformFunction)el_clear);
    xsltRegisterExtModuleFunction(BAD_CAST "mark", BAD_CAST "urn:e", fn_mark);
    for (i = 0; i < sizeof bodies / sizeof *bodies; i++) {
        char sheet[4000], label[20]; xsltStylesheetPtr st; xmlDocPtr res;
        snprintf(sheet, sizeof sheet, "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' xmlns:my='urn:my'"
            " xmlns:exsl='http://exslt.org/common' xmlns:func='http://exslt.org/functions' extension-element-prefixes='e exsl func' exclude-result-prefixes='my'>"
            "<xsl:output omit-xml-declaration='yes'/>%s"
            "<func:function name='my:f'><xsl:param name='n'/><func:result><xsl:if test='$n &gt; 1'><xsl:copy-of select='my:f($n - 1)'/></xsl:if><e:put>f</e:put><xsl:value-of select='$n'/></func:result></func:function>"
            "<xsl:template name='t'><xsl:param name='p'/><xsl:copy-of select='$p'/></xsl:template>"
            "<xsl:template match='r'><R><e:put/></R></xsl:template><xsl:template match='/'>%s</xsl:template></xsl:stylesheet>",
            i == 7 ? "<xsl:variable name='g'><g1/><e:put>glob</e:put></xsl:variable><xsl:param name='h'>a<e:text/>b</xsl:param>" : "", bodies[i]);
        calls = 0; st = t_style(sheet); if (!st) { printf("%d: no stylesheet\n", (int)i); continue; }
        res = xsltApplyStylesheet(st, in, NULL); snprintf(label, sizeof label, " %d", (int)i); t_show(label, res, st);
        if (res) xmlFreeDoc(res); xsltFreeStylesheet(st);
        if (i == 11) { t_cat("variable_insert.tmp"); remove("variable_insert.tmp"); printf("\n"); }
    }
    xmlFreeDoc(in);
    return t_done();
}
