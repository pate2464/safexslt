/* Security preferences: forbid reading, and let a callback decide about every written file. */
#include "t.h"
static int chk(xsltSecurityPrefsPtr s, xsltTransformContextPtr c, const char *v) { (void)s; (void)c; printf("check %s\n", v); return strstr(v, "ok") != NULL; }
static int there(const char *f) { FILE *h = fopen(f, "rb"); if (h) fclose(h); return h != NULL; }
int main(void) {
    const char *x[] = {XSL("<xsl:template match='/'><o><xsl:copy-of select='document(\"style.xsl\")'/></o></xsl:template>"),
        XSL("<xsl:template match='/'><o><xsl:document href='ok.xml'><a/></xsl:document></o></xsl:template>"),
        XSL("<xsl:template match='/'><o><xsl:document href='no.xml'><a/></xsl:document></o></xsl:template>")};
    xsltSecurityPrefsPtr s; xsltStylesheetPtr st; xmlDocPtr in, res; xsltTransformContextPtr c; int i;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet); s = xsltNewSecurityPrefs();
    printf("set %d", xsltSetSecurityPrefs(s, XSLT_SECPREF_READ_FILE, xsltSecurityForbid)); printf(" %d\n", xsltSetSecurityPrefs(s, XSLT_SECPREF_WRITE_FILE, chk));
    printf("get %d %d\n", xsltGetSecurityPrefs(s, XSLT_SECPREF_WRITE_FILE) == chk, xsltGetSecurityPrefs(s, XSLT_SECPREF_READ_NETWORK) == NULL);
    in = t_doc("<r/>", "in.xml");
    for (i = 0; i < 3; i++) {
        st = t_style(x[i]); c = xsltNewTransformContext(st, in); printf("ctx %d\n", xsltSetCtxtSecurityPrefs(s, c));
        res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); printf("state %d\n", c->state); t_show("sec", res, st);
        xmlFreeDoc(res); xsltFreeTransformContext(c); xsltFreeStylesheet(st);
    }
    printf("files %d %d\n", there("ok.xml"), there("no.xml"));
    xsltSetDefaultSecurityPrefs(s); printf("default %d\n", xsltGetDefaultSecurityPrefs() == s); xsltSetDefaultSecurityPrefs(NULL);
    xsltFreeSecurityPrefs(s); xmlFreeDoc(in);
    return t_done();
}
