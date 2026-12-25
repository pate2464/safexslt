/* Saving result trees that a host built or changed itself, output settings it changed, and the messages of both. */
#include "t.h"
#include <stdarg.h>
#include <libxml/HTMLtree.h>
#include <libxslt/xsltutils.h>
static void say(void *c, const char *f, ...) { char b[2000]; va_list ap; (void)c; va_start(ap, f); vsnprintf(b, sizeof b, f, ap); va_end(ap); printf("  message: %s%s", b, *b && b[strlen(b) - 1] == '\n' ? "" : "|\n"); }
#define X11 "-//W3C//DTD XHTML 1.0 Strict//EN"
#define X1S "http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd"
static const char *outs[] = {"", "<xsl:output indent='yes'/>", "<xsl:output omit-xml-declaration='yes' indent='no' encoding='UTF-8'/>", "<xsl:output doctype-system='s.dtd'/>", "<xsl:output doctype-public='p' doctype-system='s.dtd' indent='yes'/>",
    "<xsl:output method='html'/>", "<xsl:output method='html' indent='no' doctype-public='hp' doctype-system='hs'/>", "<xsl:output method='html' version='4.0' encoding='iso-8859-1'/>",
    "<xsl:output method='xml' doctype-public='" X11 "' doctype-system='" X1S "'/>", "<xsl:output method='text'/>", "<xsl:output method='xhtml'/>", "<xsl:output method='xhtml' doctype-system='s.dtd'/>", NULL};
static const char *docs[] = {"<r><a/><b>t</b></r>", "<!DOCTYPE r SYSTEM 'own.dtd'><r><a/></r>", "<!DOCTYPE r PUBLIC 'pub' 'own.dtd'><r><a/></r>", "<!DOCTYPE r><r><a/></r>",
    "<!--c--><!DOCTYPE r SYSTEM 'own.dtd'><!--d--><r><a/></r><!--e-->", "<!DOCTYPE r [<!ELEMENT r (a|b)*><!ELEMENT a EMPTY><!ATTLIST r k CDATA 'v' n ID #IMPLIED><!ENTITY e 'text&#38;#38; &#37; \"q'><!ENTITY x SYSTEM 'x.xml'><!NOTATION no PUBLIC 'q' 'r'><!ENTITY u SYSTEM 'u.gif' NDATA no><?p i?><!--in-->]><r><a/>&e;</r>",
    "<!DOCTYPE html PUBLIC '" X11 "' '" X1S "'><html><head><title/></head><body><br/><p/><a name='q'/></body></html>", "<!DOCTYPE html><html><head><title/></head><body><br/><p/></body></html>", "<html><head/><body><br/><p/></body></html>",
    "<?p i?><!DOCTYPE r PUBLIC \"it's\" 'x\"y'><r/>", NULL};
static void built(void) {
    int i, k;
    for (i = 0; outs[i]; i++) {
        char b[900]; xsltStylesheetPtr st; snprintf(b, sizeof b, XSL("%s<xsl:template match='/'><r/></xsl:template>"), outs[i]); st = t_style(b);
        printf("== %s\n", outs[i]);
        for (k = 0; docs[k]; k++) {
            xmlDocPtr d = xmlReadMemory(docs[k], (int)strlen(docs[k]), "d.xml", NULL, XML_PARSE_NOENT); char l[20]; snprintf(l, sizeof l, "%d/%d", i, k);
            if (k % 2) { xmlFree((void *)d->version); d->version = xmlStrdup(BAD_CAST "1.1"); }
            t_show(l, d, st); xmlFreeDoc(d);
        }
        xsltFreeStylesheet(st);
    }
}
static void changed(void) {
    static const char *how[] = {"no DTD", "own DTD", "html type", "comment first", "renamed", NULL}; int i, k;
    xmlDocPtr in = t_doc("<r/>", "in.xml");
    for (i = 0; outs[i]; i++) for (k = 0; how[k]; k++) {
        char b[900]; xsltStylesheetPtr st; xmlDocPtr d; xmlDtdPtr t;
        snprintf(b, sizeof b, XSL("%s<xsl:template match='/'><html><head/><br/></html></xsl:template>"), outs[i]); st = t_style(b);
        d = xsltApplyStylesheet(st, in, NULL); if (!d) { printf("%s: no result\n", outs[i]); xsltFreeStylesheet(st); break; }
        t = xmlGetIntSubset(d); printf("[%s] %s, DTD %s\n", outs[i], how[k], t ? t_s(t->name) : "none");
        if (k < 2 && t) { xmlUnlinkNode((xmlNodePtr)t); xmlFreeDtd(t); d->intSubset = NULL; }
        if (k == 1) xmlCreateIntSubset(d, BAD_CAST "own", BAD_CAST "o-p", BAD_CAST "o-s");
        if (k == 2) d->type = XML_HTML_DOCUMENT_NODE;
        if (k == 3) xmlAddPrevSibling(d->children, xmlNewDocComment(d, BAD_CAST "first"));
        if (k == 4) xmlNodeSetName(xmlDocGetRootElement(d), BAD_CAST "other");
        t_show("changed", d, st); xmlFreeDoc(d); xsltFreeStylesheet(st);
    }
    xmlFreeDoc(in);
}
static void set(const xmlChar **f, const char *v) { if (*f) xmlFree((void *)*f); *f = v ? xmlStrdup(BAD_CAST v) : NULL; }
static void settings(void) {
    static const char *body[] = {"<xsl:output version='1.1'/>", "<xsl:output method='html'/>", "<xsl:output method='html' version='4.01'/>", "<xsl:output method='text'/>", NULL};
    static const char *vers[] = {NULL, "1.1", "4.0", "4.01strict", "x", NULL}; int i, k; xmlDocPtr in = t_doc("<r/>", "in.xml");
    for (i = 0; body[i]; i++) for (k = 0; k < 5; k++) {
        char b[900]; xsltStylesheetPtr st; xmlDocPtr d;
        snprintf(b, sizeof b, XSL("%s<xsl:template match='/'><html><br/></html></xsl:template>"), body[i]); st = t_style(b);
        set((const xmlChar **)&st->version, vers[k]); printf("[%s] version %s\n", body[i], vers[k] ? vers[k] : "NULL");
        d = xsltApplyStylesheet(st, in, NULL); if (d) printf("document version %s\n", t_s(d->version)); t_show("settings", d, st); if (d) xmlFreeDoc(d); xsltFreeStylesheet(st);
    }
    for (i = 0; i < 4; i++) {
        static const char *m[] = {"bogus", "xhtml", "q:own", "html"}; xsltStylesheetPtr st = t_style(XSL("<xsl:template match='/'><html><br/></html></xsl:template>")); xmlDocPtr d; int rc; xmlOutputBufferPtr o;
        printf("[method %s]\n", m[i]); d = xsltApplyStylesheet(st, in, NULL);
        set((const xmlChar **)&st->method, m[i]); if (i) set((const xmlChar **)&st->methodURI, i == 3 ? "" : "urn:m");
        { xmlDocPtr e = xsltApplyStylesheet(st, in, NULL); printf("result %d\n", e != NULL); if (e) xmlFreeDoc(e); }
        t_show("settings", d, st); o = xmlAllocOutputBuffer(NULL); rc = xsltSaveResultTo(o, d, st); printf("to a buffer %d\n", rc); xmlOutputBufferClose(o);
        rc = xsltSaveResultToFilename("out.txt", d, st, 0); printf("to a file %d\n", rc); t_cat("out.txt"); remove("out.txt"); xmlFreeDoc(d); xsltFreeStylesheet(st);
    }
    xmlFreeDoc(in);
}
int main(void) {
    t_init(); xmlSetGenericErrorFunc(NULL, say); xsltSetGenericErrorFunc(NULL, say);
    built(); changed(); settings();
    return t_done();
}
