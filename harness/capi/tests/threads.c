/* One stylesheet used by 4 threads at once, each with its own input, as web servers do. */
#include "t.h"
#ifdef _WIN32
#include <windows.h>
#include <process.h>
#define RET unsigned __stdcall
#else
#include <pthread.h>
#define RET void *
#endif
static xsltStylesheetPtr st; static char out[4][300];
static RET work(void *p) {
    int id = (int)(size_t)p, i, n; char b[100];
    snprintf(b, sizeof b, "<r><i>%d</i><i>%d</i></r>", id, id * 10);
    for (i = 0; i < 200; i++) {
        xmlDocPtr d = t_doc(b, "in.xml"), r = xsltApplyStylesheet(st, d, NULL); xmlChar *s = NULL;
        if (r) xsltSaveResultToString(&s, &n, r, st);
        if (s && !out[id][0]) snprintf(out[id], sizeof out[id], "%s", (char *)s);
        else if (!s || strcmp((char *)s, out[id])) { strcpy(out[id], "CHANGED OR FAILED\n"); i = 200; }
        if (s) xmlFree(s);
        xmlFreeDoc(r); xmlFreeDoc(d);
    }
    return 0;
}
int main(void) {
    int i;
#ifdef _WIN32
    HANDLE h[4]; _setmode(_fileno(stdout), _O_BINARY);
#else
    pthread_t h[4];
#endif
    xmlInitParser(); xsltInit();
    st = t_style(XSL("<xsl:key name='k' match='i' use='.'/><xsl:variable name='s' select='sum(//i)'/><xsl:template match='/'><o s='{$s}'><xsl:for-each select='//i'><xsl:sort select='.' order='descending' data-type='number'/><v><xsl:value-of select='key(\"k\",.)'/></v></xsl:for-each></o></xsl:template>"));
    for (i = 0; i < 4; i++) {
#ifdef _WIN32
        h[i] = (HANDLE)_beginthreadex(NULL, 0, work, (void *)(size_t)i, 0, NULL);
#else
        pthread_create(&h[i], NULL, work, (void *)(size_t)i);
#endif
    }
    for (i = 0; i < 4; i++) {
#ifdef _WIN32
        WaitForSingleObject(h[i], INFINITE); CloseHandle(h[i]);
#else
        pthread_join(h[i], NULL);
#endif
        printf("%d %s", i, out[i]);
    }
    xsltFreeStylesheet(st); xsltCleanupGlobals(); xmlCleanupParser();
    return 0;
}
