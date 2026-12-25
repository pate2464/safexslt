/* What a host finds in a document that the library's own loader read: the DTD with its declarations, IDs, encoding, version. */
#include "t.h"
#include <libxslt/documents.h>
#include <libxml/valid.h>
#include <libxml/entities.h>
static void dump(const char *what, xmlDocPtr d) {
    xmlChar *b; int n; xmlDocDumpMemory(d, &b, &n); printf("%s, %d bytes:\n%s\n", what, n, b); xmlFree(b);
}
static void ent(xmlDocPtr d, const char *name) {
    xmlEntityPtr e = xmlGetDocEntity(d, BAD_CAST name); if (!e) { printf("entity %s: none\n", name); return; }
    printf("entity %s: type %d, content %s, orig %s, public %s, system %s, uri %s, length %d\n", name, e->etype, t_s(e->content), t_s(e->orig), t_s(e->ExternalID), t_s(e->SystemID), e->URI ? "set" : "null", e->length);
}
static void look(const char *file, int options) {
    xmlDocPtr d = xsltDocDefaultLoader(BAD_CAST file, NULL, options, NULL, XSLT_LOAD_DOCUMENT); xmlNodePtr n; xmlAttrPtr a; xmlDtdPtr t; const char *ids[] = {"one", "two", "three", "x", "none"}; int i;
    if (!d) { printf("%s: not loaded\n", file); return; }
    printf("== %s: version %s, encoding %s, standalone %d, charset %d, properties %d, flags %d\n", file, t_s(d->version), t_s(d->encoding), d->standalone, d->charset, d->properties & 3, d->parseFlags);
    for (n = d->children; n; n = n->next) printf("top %d %s line %ld\n", n->type, t_s(n->name), xmlGetLineNo(n));
    for (i = 0; i < 2; i++) { t = i ? d->extSubset : d->intSubset; if (!t) { printf("subset %d: none\n", i); continue; }
        printf("subset %d: %s, public %s, system %s, linked %d\n", i, t_s(t->name), t_s(t->ExternalID), t_s(t->SystemID), t->parent == d);
        for (n = t->children; n; n = n->next) printf(" %d %s%s%d\n", n->type, t_s(n->name), n->type < 9 ? " line " : "", n->type < 9 ? n->line : 0); }
    for (i = 0; i < 5; i++) { a = xmlGetID(d, BAD_CAST ids[i]); printf("id %s: %s %d\n", ids[i], a ? t_s(a->parent->name) : "none", a ? a->atype : 0); }
    printf("refs: %d\n", xmlGetRefs(d, BAD_CAST "one") != NULL); ent(d, "e"); ent(d, "nested"); ent(d, "ext"); ent(d, "pic"); ent(d, "outer"); ent(d, "gone");
    { xmlElementPtr e = xmlGetDtdElementDesc(d->intSubset, BAD_CAST "item"); if (e) { printf("item: type %d, first attribute %s\n", e->etype, e->attributes ? t_s(e->attributes->name) : "none"); } }
    dump(file, d); xmlFreeDoc(d);
}
int main(void) {
    int o = XML_PARSE_NOENT | XML_PARSE_DTDLOAD | XML_PARSE_DTDATTR | XML_PARSE_NOCDATA;
    t_init(); xmlSetGenericErrorFunc(NULL, t_quiet);
    t_put("ld_ext.dtd", "<!-- outer --><!ELEMENT more (a)><!ENTITY outer 'from outside'><!ENTITY e 'second'><!ATTLIST more kind (x|y) 'x'><!ATTLIST item k CDATA 'other'>");
    t_put("ld_full.xml", "<?xml version='1.0' encoding='ISO-8859-1' standalone='no'?>\n<!-- before --><?pi one?>\n<!DOCTYPE doc PUBLIC '-//T//T' 'ld_ext.dtd' [\n"
        "<!ELEMENT doc (item*, (p|q)+, r?)>\n<!ELEMENT item (#PCDATA|b|c)*>\n<!ELEMENT p EMPTY><!ELEMENT q ANY>\n<!ELEMENT r (#PCDATA)>\n<!ELEMENT s ((a?|b*)*,(c+)?,((d,e)|f))><!ELEMENT n:s (t)>\n"
        "<!-- inside --><?pi two?>\n<!ATTLIST item id ID #REQUIRED ref IDREF #IMPLIED k CDATA 'v' f CDATA #FIXED \"a'b\" n (yes|no) 'yes' xml:lang NMTOKEN #IMPLIED>\n<!ATTLIST late w NOTATION (gif) #IMPLIED><!ATTLIST item k CDATA 'again'>\n"
        "<!NOTATION gif PUBLIC '-//B' 'viewer'>\n"
        "<!ENTITY e 'text &#65; &lt;'><!ENTITY nested '<b>&e;</b>'><!ENTITY % pe 'param'><!ENTITY % pex SYSTEM 'gone.ent'><!ENTITY ext SYSTEM 'ld_gone.xml'><!ENTITY pic PUBLIC '-//X' 'a.gif' NDATA gif><!ENTITY e 'late'>\n]>\n"
        "<!-- between --><doc><item id='one' ref='one'>&e;</item><item id='two' k=''>&nested;&outer;</item><p xml:id='x'/></doc><!-- after -->");
    t_put("ld_pe.ent", "<!ENTITY frompe 'x'>\n\n<!-- in the entity -->\n<!ELEMENT pe (a)>\n");
    t_put("ld_pe.xml", "<!DOCTYPE r [\n<!ENTITY % pe SYSTEM 'ld_pe.ent'>\n%pe;\n<!-- after it -->\n<!ENTITY % in '<!ELEMENT in (b)>\n\n<!ATTLIST in z CDATA #IMPLIED>'>%in;\n]>\n<r>\n&frompe;<b/></r>");
    t_put("ld_plain.xml", "<?xml version='1.0' standalone='yes'?><r xml:id='x'/>"); t_put("ld_none.xml", "<r><![CDATA[c]]></r>"); t_put("ld_short.xml", "<!DOCTYPE r [<!NOTATION png PUBLIC '-//P'>]><r/>"); t_put("ld_sys.xml", "<?xml version='1.0' encoding='utf-8'?><!DOCTYPE r SYSTEM 'ld_gone.dtd'><r/>");
    look("ld_full.xml", o); look("ld_full.xml", XML_PARSE_NOENT); look("ld_pe.xml", o); look("ld_plain.xml", o); look("ld_none.xml", o); look("ld_short.xml", o); look("ld_sys.xml", o); look("ld_gone2.xml", o);
    remove("ld_ext.dtd"); remove("ld_full.xml"); remove("ld_plain.xml"); remove("ld_pe.xml"); remove("ld_pe.ent"); remove("ld_none.xml"); remove("ld_short.xml"); remove("ld_sys.xml");
    return t_done();
}
