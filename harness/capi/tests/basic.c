/* Parse, transform and print; the same stylesheet and input three times. */
#include "t.h"
int main(void) {
    xsltStylesheetPtr st; xmlDocPtr in, res; int i;
    t_init();
    st = t_style(XSL("<xsl:template match='/'><out n='{count(//i)}'><xsl:for-each select='//i'><xsl:sort select='.' data-type='number'/><v><xsl:value-of select='.'/></v></xsl:for-each></out></xsl:template>"));
    in = t_doc("<r><i>10</i><i>9</i><i>100</i></r>", "in.xml");
    for (i = 0; i < 3; i++) { res = xsltApplyStylesheet(st, in, NULL); t_show("run", res, st); xmlFreeDoc(res); }
    xmlFreeDoc(in); xsltFreeStylesheet(st); xsltFreeStylesheet(NULL);
    return t_done();
}
