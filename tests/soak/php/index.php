<?php
/* One request of the PHP endurance run (check.py asks for it): ?do=<what>&case=<a case of tests/cases/soak-*>&n=<number>.
 * The answer is the result document, or "error: " and libxml's messages. */
libxml_use_internal_errors(true);

function load(string $xml, bool $file = false): DOMDocument
{
    $doc = new DOMDocument();
    if (!($file ? $doc->load($xml) : $doc->loadXML($xml))) {
        fail();
    }
    return $doc;
}

function fail(): never
{
    $lines = array_map(fn ($e) => trim($e->message), libxml_get_errors());
    exit('error: ' . implode(' / ', $lines));
}

function sheet(string $body): string
{
    return '<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:php="http://php.net/xsl" '
        . 'exclude-result-prefixes="php"><xsl:output omit-xml-declaration="yes"/>' . $body . '</xsl:stylesheet>';
}

function processor(DOMDocument $style): XSLTProcessor
{
    $xslt = new XSLTProcessor();
    if (!@$xslt->importStylesheet($style)) {
        fail();
    }
    return $xslt;
}

function shout(array $nodes, string $end): string
{
    return strtoupper($nodes[0]->textContent) . $end;
}

$case = dirname(__DIR__, 2) . '/cases/' . basename($_GET['case'] ?? 'soak-rss');
$n = (int) ($_GET['n'] ?? 0);
header('Content-Type: application/octet-stream');
switch ($_GET['do'] ?? '') {
    case 'new':
        echo processor(load("$case/style.xsl", true))->transformToXml(load("$case/input.xml", true));
        break;
    case 'cached':
        // One compiled stylesheet, several documents.
        $xslt = processor(load("$case/style.xsl", true));
        $first = $xslt->transformToXml(load("$case/input.xml", true));
        for ($i = 0; $i < 4; $i++) {
            if ($xslt->transformToXml(load("$case/input.xml", true)) !== $first) {
                exit('error: the stylesheet gives another answer the second time');
            }
        }
        echo $first;
        break;
    case 'callback':
        $xslt = processor(load(sheet('<xsl:param name="end"/><xsl:template match="/x"><o><xsl:value-of select="php:function(\'shout\', a, string($end))"/>'
            . '<xsl:value-of select="php:functionString(\'strrev\', b)"/></o></xsl:template>')));
        $xslt->registerPHPFunctions(['shout', 'strrev']);
        $xslt->setParameter('', 'end', "!$n");
        echo $xslt->transformToXml(load('<x><a>loud</a><b>desserts</b></x>'));
        break;
    case 'broken-style':
        echo processor(load(sheet('<xsl:template match="/"><xsl:value-of/></xsl:template>')))->transformToXml(load('<x/>'));
        break;
    case 'broken-input':
        echo processor(load(sheet('')))->transformToXml(load("<x><y>$n</x>"));
        break;
    default:
        http_response_code(404);
}
