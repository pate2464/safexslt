/* Hosts read (and some write) fields of xsltStylesheet directly, often through XSLT_GET_IMPORT_*. */
#include "t.h"
int main(void) {
    xsltStylesheetPtr ss; xmlDocPtr in, res; const xmlChar *m, *e, *pub, *mt; int ind, omit, sa;
    t_init();
    t_put("i.xsl", XSL("<xsl:output method='html' encoding='US-ASCII' indent='no' doctype-public='PUB' media-type='a/b'/>"));
    ss = t_style(XSL("<xsl:import href='i.xsl'/><xsl:output indent='yes' omit-xml-declaration='yes'/><xsl:param name='p' select='1'/><xsl:template match='/'><html><body>&#233;</body></html></xsl:template><xsl:template name='n'/>"));
    XSLT_GET_IMPORT_PTR(m, ss, method) XSLT_GET_IMPORT_PTR(e, ss, encoding) XSLT_GET_IMPORT_PTR(pub, ss, doctypePublic) XSLT_GET_IMPORT_PTR(mt, ss, mediaType)
    XSLT_GET_IMPORT_INT(ind, ss, indent) XSLT_GET_IMPORT_INT(omit, ss, omitXmlDeclaration) XSLT_GET_IMPORT_INT(sa, ss, standalone)
    printf("%s %s %s %s indent=%d omit=%d standalone=%d\n", t_s(m), t_s(e), t_s(pub), t_s(mt), ind, omit, sa);
    printf("doc %s errors=%d warnings=%d imports=%d next=%d parent=%d dict=%d\n", ss->doc ? t_s(ss->doc->URL) : "-", ss->errors, ss->warnings, ss->imports != NULL, ss->imports && ss->imports->next != NULL, ss->imports && ss->imports->parent == ss, ss->dict != NULL);
    in = t_doc("<r/>", "in.xml"); res = xsltApplyStylesheet(ss, in, NULL); printf("result type %d\n", res->type); t_show("html", res, ss); xmlFreeDoc(res);
    if (ss->method) xmlFree(ss->method);
    ss->method = xmlStrdup(BAD_CAST "text"); ss->indent = 0; /* the host overrides the output settings */
    res = xsltApplyStylesheet(ss, in, NULL); t_show("as text", res, ss); xmlFreeDoc(res);
    xmlFreeDoc(in); xsltFreeStylesheet(ss);
    return t_done();
}
