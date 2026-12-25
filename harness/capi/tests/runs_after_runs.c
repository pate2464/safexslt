/* One run leaves nothing behind for the next: after a failed one, a stopped one, a deep one, a pause, and in a child process
 * (a web server transforms, forks, and transforms again). */
#include "t.h"
#ifndef _WIN32
#include <sys/wait.h>
#include <unistd.h>
#endif
static xsltStylesheetPtr good, bad, stops, deep;
static xmlDocPtr in;
static void one(const char *label, xsltStylesheetPtr st) {
    xmlDocPtr res = xsltApplyStylesheet(st, in, NULL);
    t_show(label, res, st);
    if (res) xmlFreeDoc(res);
}
static void nap(void) {
#ifdef _WIN32
    _sleep(300);
#else
    usleep(300000);
#endif
}
int main(void) {
    int i;
    t_init();
    xsltSetGenericErrorFunc(NULL, t_quiet); xmlSetGenericErrorFunc(NULL, t_quiet);
    in = t_doc("<r><a>1</a><a>2</a></r>", "in.xml");
    good = t_style(XSL("<xsl:template match='/'><o><xsl:for-each select='//a'><b><xsl:value-of select='.'/></b></xsl:for-each></o></xsl:template>"));
    bad = t_style(XSL("<xsl:template match='/'><o><xsl:value-of select='$none'/></o></xsl:template>"));
    stops = t_style(XSL("<xsl:template match='/'><o><xsl:message terminate='yes'>end</xsl:message></o></xsl:template>"));
    deep = t_style(XSL("<xsl:template match='/'><o><xsl:call-template name='t'/></o></xsl:template>"
        "<xsl:template name='t'><xsl:param name='n' select='900'/><xsl:if test='$n &gt; 0'><xsl:call-template name='t'><xsl:with-param name='n' select='$n - 1'/>"
        "</xsl:call-template></xsl:if><xsl:if test='$n = 0'>bottom</xsl:if></xsl:template>"));
    for (i = 0; i < 3; i++) {
        one("good", good); one("bad", bad); one("good", good); one("stops", stops); one("good", good); one("deep", deep);
    }
    nap();
    one("after a pause", good);
#ifndef _WIN32
    fflush(stdout);
    for (i = 0; i < 3; i++) {
        pid_t child = fork(); int status = -1;
        if (!child) {
            xmlDocPtr res; int k; alarm(20); /* a child that waits for a thread of its parent would wait for ever */
            for (k = 0; k < 3; k++) { if (!(res = xsltApplyStylesheet(good, in, NULL))) _exit(3); xmlFreeDoc(res); }
            _exit(0);
        }
        waitpid(child, &status, 0);
        if (status) printf("child: %d\n", status);
        one("the parent", good);
    }
#else
    for (i = 0; i < 3; i++) one("the parent", good);
#endif
    xsltFreeStylesheet(good); xsltFreeStylesheet(bad); xsltFreeStylesheet(stops); xsltFreeStylesheet(deep); xmlFreeDoc(in);
    return t_done();
}
