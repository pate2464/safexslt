/* Programs walk the result with plain libxml2: every link, name, namespace and type must be right. */
#include "t.h"
static void walk(xmlNodePtr n, int d, xmlDocPtr doc) {
    xmlNodePtr prev = NULL;
    for (; n; prev = n, n = n->next) {
        xmlAttrPtr a; xmlNsPtr s; xmlNodePtr k, last = NULL;
        printf("%*s%d %s doc=%d prev=%d", d * 2, "", n->type, t_s(n->name), n->doc == doc, n->prev == prev);
        if (n->type != XML_ELEMENT_NODE) {
            if (n->type != XML_DTD_NODE) printf(" '%s'", t_s(n->content));
            if (n->type == XML_TEXT_NODE) printf(" noenc=%d", !strcmp(t_s(n->name), "textnoenc"));
            printf("\n"); continue;
        }
        printf(" ns=%s|%s\n", n->ns ? t_s(n->ns->prefix) : "-", n->ns ? t_s(n->ns->href) : "-");
        for (s = n->nsDef; s; s = s->next) printf("%*s  xmlns:%s=%s\n", d * 2, "", t_s(s->prefix), t_s(s->href));
        for (a = n->properties; a; a = a->next) {
            xmlChar *v = xmlNodeGetContent((xmlNodePtr)a);
            printf("%*s  @%s ns=%s '%s' parent=%d atype=%d\n", d * 2, "", t_s(a->name), a->ns ? t_s(a->ns->href) : "-", t_s(v), a->parent == n, a->atype);
            xmlFree(v);
        }
        for (k = n->children; k; k = k->next) { last = k; if (k->parent != n) printf("BAD PARENT\n"); }
        if (last != n->last) printf("BAD LAST\n");
        walk(n->children, d + 1, doc);
    }
}
int main(void) {
    xsltStylesheetPtr st; xmlDocPtr in, res, copy; xmlNodePtr n, k; xmlChar *m; int len;
    t_init();
    st = t_style(XSL("<xsl:output doctype-public='-//P' doctype-system='s.dtd' encoding='ISO-8859-1' standalone='yes'/><xsl:template match='/'><xsl:comment>c</xsl:comment><xsl:processing-instruction name='pi'>d</xsl:processing-instruction>"
        "<a xmlns='urn:d' xmlns:p='urn:p' p:x='1' y='&lt;&amp;'><p:b/>t1<xsl:text disable-output-escaping='yes'>&lt;raw></xsl:text><xsl:copy-of select='//k'/><xsl:element name='q:e' namespace='urn:q'><xsl:attribute name='xml:id'>i1</xsl:attribute></xsl:element></a></xsl:template>"));
    in = t_doc("<r xmlns:z='urn:z'><k z:a='1'><!--in--><![CDATA[cd]]></k></r>", "in.xml");
    res = xsltApplyStylesheet(st, in, NULL);
    printf("doc type=%d version=%s encoding=%s standalone=%d url=%s root=%s\n", res->type, t_s(res->version), t_s(res->encoding), res->standalone, t_s(res->URL), t_s(xmlDocGetRootElement(res)->name));
    if (res->intSubset) printf("dtd %s %s %s\n", t_s(res->intSubset->name), t_s(res->intSubset->ExternalID), t_s(res->intSubset->SystemID));
    walk(res->children, 0, res);
    xmlFreeDoc(in); /* the result must not depend on the source document ... */
    xsltFreeStylesheet(st); /* ... nor on the stylesheet */
    n = xmlDocGetRootElement(res); /* the host may change the tree: names may live in a dict or come from malloc */
    xmlNodeSetName(n, BAD_CAST "renamed"); xmlNewProp(n, BAD_CAST "new", BAD_CAST "v"); xmlUnsetProp(n, BAD_CAST "y");
    k = n->children; xmlUnlinkNode(k); xmlFreeNode(k);
    xmlNodeAddContent(n, BAD_CAST "tail"); xmlNewChild(n, NULL, BAD_CAST "kid", BAD_CAST "x");
    copy = xmlCopyDoc(res, 1); xmlFreeDoc(res);
    xmlDocDumpMemory(copy, &m, &len); printf("%d %s", len, (char *)m); xmlFree(m); xmlFreeDoc(copy);
    return t_done();
}
