/* Extension code that changes what the run has already written at the insert point; the stylesheet then goes on there. */
#include "t.h"
static void drop(xmlNodePtr n) { xmlUnlinkNode(n); xmlFreeNode(n); }
static void set_text(xmlNodePtr p, const char *s) {
    while (p->children && p->children->type == XML_TEXT_NODE) drop(p->children);
    { xmlNodePtr t = xmlNewDocText(p->doc, BAD_CAST s); if (p->children) xmlAddPrevSibling(p->children, t); else xmlAddChild(p, t); }
}
static void edit(xsltTransformContextPtr c, const char *how) {
    xmlNodePtr p = c->insert;
    if (!strcmp(how, "text")) set_text(p, "HOST");
    else if (!strcmp(how, "same")) set_text(p, "a");
    else if (!strcmp(how, "clear")) while (p->last) drop(p->last);
    else if (!strcmp(how, "last")) { if (p->last) drop(p->last); }
    else if (!strcmp(how, "first")) { if (p->children) drop(p->children); }
    else if (!strcmp(how, "more")) xmlAddChild(p, xmlNewDocText(p->doc, BAD_CAST "+"));
    else if (!strcmp(how, "elem")) xmlNewChild(p, NULL, BAD_CAST "h", BAD_CAST "in");
    else if (!strcmp(how, "comment")) xmlAddChild(p, xmlNewDocComment(p->doc, BAD_CAST "c"));
    else if (!strcmp(how, "unset")) xmlUnsetProp(p, BAD_CAST "k");
    else if (!strcmp(how, "set")) xmlSetProp(p, BAD_CAST "k", BAD_CAST "host");
}
static void el_edit(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    (void)node; (void)comp; edit(c, (const char *)inst->name);
}
static void fn_edit(xmlXPathParserContextPtr p, int nargs) {
    xmlChar *how = xmlXPathPopString(p); (void)nargs;
    edit(xsltXPathGetTransformContext(p), (const char *)how); xmlFree(how); xmlXPathReturnString(p, xmlStrdup(BAD_CAST "f"));
}
static const char *const names[] = { "text", "same", "clear", "last", "first", "more", "elem", "comment", "unset", "set" };
#define N (sizeof names / sizeof *names)
int main(void) {
    static const char *const bodies[] = {
        "<o k='1'>a%sb</o>", "<o k='1'>a<i/>b%sc<j/>d</o>", "<o k='1'>%s<xsl:attribute name='k'>2</xsl:attribute>z</o>",
        "<o k='1'>a%s<xsl:attribute name='k'>2</xsl:attribute><xsl:value-of select='1'/></o>", "<o><p>x</p>%s<xsl:for-each select='//i'>t%s</xsl:for-each></o>",
        "<o k='1'><xsl:text>a</xsl:text>%s%s<xsl:copy-of select='//i'/>e</o>" };
    xmlDocPtr in; size_t i, b, f;
    t_init(); xmlSetGenericErrorFunc(NULL, t_quiet); xsltSetGenericErrorFunc(NULL, t_quiet);
    in = t_doc("<r><i>1</i><i>2</i></r>", "in.xml");
    for (i = 0; i < N; i++) xsltRegisterExtModuleElement(BAD_CAST names[i], BAD_CAST "urn:e", NULL, (xsltTransformFunction)el_edit);
    xsltRegisterExtModuleFunction(BAD_CAST "do", BAD_CAST "urn:e", fn_edit);
    for (b = 0; b < sizeof bodies / sizeof *bodies; b++) for (f = 0; f < 2; f++) for (i = 0; i < N; i++) {
        /* Two edits of one text in a row: what the real library writes then depends on where realloc put the text
         * (it remembers the address and the length of the last text it wrote). */
        if (b > 3 && (!strcmp(names[i], "text") || !strcmp(names[i], "same") || !strcmp(names[i], "more"))) continue;
        char call[100], body[600], sheet[1200], label[60]; xsltStylesheetPtr st; xmlDocPtr res;
        snprintf(call, sizeof call, f ? "<xsl:value-of select='e:do(\"%s\")'/>" : "<e:%s/>", names[i]);
        snprintf(body, sizeof body, bodies[b], call, call);
        snprintf(sheet, sizeof sheet, "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' extension-element-prefixes='e'>"
            "<xsl:output omit-xml-declaration='yes'/><xsl:template match='/'>%s</xsl:template></xsl:stylesheet>", body);
        st = t_style(sheet); res = xsltApplyStylesheet(st, in, NULL);
        snprintf(label, sizeof label, "%d %s %s", (int)b, f ? "function" : "element", names[i]); t_show(label, res, st);
        if (res) xmlFreeDoc(res); xsltFreeStylesheet(st);
    }
    xmlFreeDoc(in);
    return t_done();
}
