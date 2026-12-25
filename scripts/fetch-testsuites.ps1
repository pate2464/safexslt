# Fetches external test suites and specs (not committed; see .gitignore).
# Safe to re-run. Usage:  powershell -ExecutionPolicy Bypass -File scripts\fetch-testsuites.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$tp = Join-Path $root 'third_party'
$spec = Join-Path $root 'docs\spec'
New-Item -ItemType Directory -Force $tp, $spec | Out-Null

# 1. libxslt source (MIT licence): its tests/ dir is our main differential corpus,
#    and its C source is the behavioural reference for edge cases.
if (-not (Test-Path (Join-Path $tp 'libxslt\.git'))) {
    git clone --depth 1 https://gitlab.gnome.org/GNOME/libxslt.git (Join-Path $tp 'libxslt')
}
# 2. libxml2 source (MIT): reference for parsing/serialisation behaviour.
if (-not (Test-Path (Join-Path $tp 'libxml2\.git'))) {
    git clone --depth 1 https://gitlab.gnome.org/GNOME/libxml2.git (Join-Path $tp 'libxml2')
}

# 2a. The exact releases the oracle (lxml 6.2.1) is built from; harness/capi/build.py builds the real DLLs and xsltproc.
$rel = Join-Path $tp 'release-src'
New-Item -ItemType Directory -Force $rel | Out-Null
foreach ($f in @(
    @('libxml2/2.11/libxml2-2.11.9', '780157a1efdb57188ec474dca87acaee67a3a839c2525b2214d318228451809f'),
    @('libxslt/1.1/libxslt-1.1.45', '9acfe68419c4d06a45c550321b3212762d92f41465062ca4ea19e632ee5d216e'))) {
    $name = Split-Path $f[0] -Leaf
    if (Test-Path (Join-Path $rel "$name\CMakeLists.txt")) { continue }
    $txz = Join-Path $rel "$name.tar.xz"
    Invoke-WebRequest -UseBasicParsing -UserAgent 'safexslt-fetch' -Uri "https://download.gnome.org/sources/$($f[0]).tar.xz" -OutFile $txz
    if ((Get-FileHash $txz -Algorithm SHA256).Hash -ne $f[1]) { Remove-Item $txz; throw "$name.tar.xz: wrong checksum" }
    & "$env:SystemRoot\System32\tar.exe" -xf $txz -C $rel
    if ($LASTEXITCODE) { throw "$name.tar.xz: could not be unpacked" }
}

# 2b. Apache xalan-test (Apache-2.0), pinned: ~2,000 more differential cases written by an independent team.
#     Test data only; its Java programs are not extracted.
$xalan = Join-Path $tp 'xalan-test'
if (-not (Test-Path (Join-Path $xalan 'tests\conf'))) {
    $sha = '5120be9b3704a724ff0205b750d3cb409b62869b'
    $tgz = Join-Path $tp 'xalan-test.tar.gz'
    Invoke-WebRequest -UseBasicParsing -UserAgent 'safexslt-fetch' -Uri "https://codeload.github.com/apache/xalan-test/tar.gz/$sha" -OutFile $tgz
    New-Item -ItemType Directory -Force $xalan | Out-Null
    & "$env:SystemRoot\System32\tar.exe" -xzf $tgz -C $xalan --strip-components 1 "*/tests/conf/*" "*/tests/conferr/*" "*/tests/exslt/*" "*/LICENSE*" "*/NOTICE*"
    Remove-Item $tgz
}

# 3. W3C specs, converted to plain text.
$specs = @{
    'xslt-1.0'  = 'https://www.w3.org/TR/1999/REC-xslt-19991116'
    'xpath-1.0' = 'https://www.w3.org/TR/1999/REC-xpath-19991116/'
    'xml-1.0'   = 'https://www.w3.org/TR/2008/REC-xml-20081126/'
    'xml-names' = 'https://www.w3.org/TR/2009/REC-xml-names-20091208/'
}
foreach ($k in $specs.Keys) {
    $html = Join-Path $spec "$k.html"
    if (-not (Test-Path $html)) {
        Invoke-WebRequest -UseBasicParsing -UserAgent 'safexslt-fetch' -Uri $specs[$k] -OutFile $html
    }
    python (Join-Path $PSScriptRoot 'html2text.py') $html (Join-Path $spec "$k.txt")
}
Write-Host 'Done. Corpus: third_party\libxslt\tests   Specs: docs\spec\*.txt'
