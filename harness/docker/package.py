"""Build and test the packages of our C library inside the hosts image: package.py <wheel|deb|tarball> <repo> <exact|fixed> (harness/linux/run.sh package).

The packaging files are in crates/safexslt-capi/packaging/, called PKG here; this file runs and judges them. /ours holds
our libxslt.so.1 and libexslt.so.0, built with symbol versions and SONAMEs. No step has a network.

  PKG/linux/stage.sh <libraries> <prefix>   lays out a whole prefix: lib/ (with the unversioned links), include/, bin/xslt-config, ...
                                            Until it exists, the wheel is built with the judge's headers and an xslt-config made here.
  PKG/deb/build.sh <libraries> <folder>     writes exactly one .deb into the folder.
  PKG/linux/tarball.sh <libraries> <folder> writes exactly one .tar.gz into the folder.

wheel  lxml from source against our prefix -> a wheel -> installed into an empty environment -> lxml's own XSLT tests, on the real
       library and on ours (hosts.py). Fails when a test fails that passes in the last `hosts` run. /out/package/wheel.json
deb    installed with dpkg next to the system's libxslt: PHP, python3-lxml and xmlstarlet from Ubuntu must load ours and give the
       right output, with the system's own libxml2. After removal everything must use the system's library again. /out/package/deb.json
tarball  unpacked into an empty folder: C programs built with its pkg-config files and its xslt-config, and the real xsltproc, must
       load its libraries and give the real libraries' output. /out/package/tarball.json
"""
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

WHAT, REPO, MODE = sys.argv[1], Path(sys.argv[2]), sys.argv[3]
PKG = REPO / "crates/safexslt-capi/packaging"
OUT = Path("/out/package") / ("fixed" if sys.argv[3] == "fixed" else "")
SUFFIX = "-fixed" if MODE == "fixed" else ""
LIBRARIES = ("libxslt.so.1", "libexslt.so.0")


def sh(cmd: list[str], **kw) -> str:
    r = subprocess.run(cmd, capture_output=True, text=True, errors="replace", **kw)
    if r.returncode:
        sys.exit(f"FAILED ({r.returncode}): {' '.join(cmd)}\n{r.stdout[-3000:]}{r.stderr[-5000:]}")
    return r.stdout


def stage(prefix: Path) -> None:
    if (PKG / "linux/stage.sh").exists():
        sh(["bash", str(PKG / "linux/stage.sh"), "/ours", str(prefix)])
        return
    (prefix / "lib").mkdir(parents=True)
    (prefix / "bin").mkdir()
    for so in LIBRARIES:
        shutil.copy(f"/ours/{so}", prefix / "lib")
        (prefix / "lib" / so.rsplit(".", 1)[0]).symlink_to(so)
    for h in ("libxslt", "libexslt"):
        shutil.copytree(f"/opt/judge/include/{h}", prefix / "include" / h)
    config = prefix / "bin/xslt-config"
    config.write_text(f'#!/bin/sh\ncase "$1" in\n--version) echo 1.1.45 ;;\n--cflags) echo "-I{prefix}/include" ;;\n'
                      f'--libs) echo "-L{prefix}/lib -lxslt -lxml2 -lm" ;;\n*) exit 1 ;;\nesac\n')
    config.chmod(0o755)


def wheel() -> int:
    prefix, src, env = Path("/tmp/prefix"), Path("/tmp/lxml"), Path("/tmp/venv")
    stage(prefix)
    shutil.copytree("/src/lxml", src, ignore=shutil.ignore_patterns("*.so", "build", "__pycache__"))
    sh(["/venv/bin/python", "setup.py", "-q", "build_ext", "-j", os.environ.get("JOBS", "6"), "bdist_wheel"], cwd=src,
       env={**os.environ, "WITH_XML2_CONFIG": "/opt/judge/bin/xml2-config", "WITH_XSLT_CONFIG": str(prefix / "bin/xslt-config")})
    built = next((src / "dist").glob("*.whl"))
    shutil.copy(built, OUT)
    sh(["python3", "-m", "venv", str(env)])
    sh([str(env / "bin/pip"), "-q", "install", "--no-index", "--no-deps", str(built)])
    site = next((env / "lib").glob("python3*/site-packages"))
    shutil.copytree(src / "src/lxml/tests", site / "lxml/tests")  # the wheel leaves its tests out
    (site.parent / "doc").symlink_to("/src/lxml/doc")  # and they look for their doctests here
    r = subprocess.run([sys.executable, "-B", str(Path(__file__).with_name("hosts.py")), "lxml"],
                       env={**os.environ, "LXML_HOME": str(site), "LXML_PYTHON": str(env / "bin/python")})
    if r.returncode:
        return r.returncode
    now = json.loads(Path("/out/hosts-part.json").read_text())["lxml"]
    (OUT / "wheel.json").write_text(json.dumps(now, indent=1))
    before = Path("/out/hosts.json")
    if not before.exists():
        print("run `hosts` first; then this command also compares the two")
        return 1
    lost = sorted(set(json.loads(before.read_text())["lxml"]["passing"]) - set(now["passing"]) - set(CORRECTED if MODE == "fixed" else ()))
    print(f"{built.name}: " + (f"fails, but passes in `hosts`: {', '.join(lost)}" if lost else "every test that passes in `hosts` passes with the wheel"))
    return 1 if lost else 0


STYLE = """<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:s="http://exslt.org/strings" exclude-result-prefixes="s">
<xsl:output omit-xml-declaration="yes"/><xsl:param name="p"/><xsl:key name="k" match="i" use="@n"/>
<xsl:template match="/"><o p="{$p}"><xsl:for-each select="r/i"><xsl:sort select="." order="descending" data-type="number"/>
<v><xsl:value-of select="."/></v></xsl:for-each><k><xsl:value-of select="key('k','b')"/></k><s><xsl:value-of select="s:padding(3,'x')"/></s></o></xsl:template>
</xsl:stylesheet>"""
INPUT = "<r><i n='a'>2</i><i n='b'>10</i></r>"
WANT = '<o p="q"><v>10</v><v>2</v><k>10</k><s>xxx</s></o>'
# The original answers this with its mistake: the text around Infinity is lost. One stylesheet function per library.
MISTAKE = """<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:d="http://exslt.org/dates-and-times">
<xsl:output method="text"/><xsl:template match="/"><xsl:value-of select="concat(format-number(1 div 0, '[0]'), ' ', d:add('2000-01-01T00:00:00', 'PT1S'))"/></xsl:template>
</xsl:stylesheet>"""
ANSWERS = {"exact": "Infinity 2000-01-01T00:00:01Z", "fixed": "[Infinity] 2000-01-01T00:00:01"}
# lxml's tests that expect a mistake: the row of docs/guide/exact-and-fixed.md that corrects it.
CORRECTED = {"errors/misplaced-param": 9, "errors/misplaced-param@file": 9, "lxml.tests.test_xslt.ETreeEXSLTTestCase.test_exslt_math": 11}
PHP = """$x=new XSLTProcessor; $s=new DOMDocument; $s->load('/tmp/t/s.xsl'); $x->importStylesheet($s); $x->setParameter('','p','q');
$d=new DOMDocument; $d->load('/tmp/t/i.xml'); echo $x->transformToXml($d);"""
PYTHON = """from lxml import etree
print(etree.XSLT(etree.parse('/tmp/t/s.xsl'))(etree.parse('/tmp/t/i.xml'), p=etree.XSLT.strparam('q')), end='')"""


def build_id(so: Path) -> str:
    """What the linker stamped on a library. Stripping it, as a package may, does not change this."""
    m = re.search(r"Build ID: (\w+)", sh(["readelf", "-n", str(so)]))
    return m[1] if m else sys.exit(f"{so} has no build ID")


def deb() -> int:
    script = PKG / "deb/build.sh"
    if not script.exists():
        sys.exit(f"{script.relative_to(REPO)} does not exist")
    for old in OUT.glob("*.deb"):
        old.unlink()
    sh(["bash", str(script), "/ours", str(OUT), MODE])
    debs = list(OUT.glob("*.deb"))
    if len(debs) != 1:
        sys.exit(f"build.sh must write exactly one .deb, not {len(debs)}")
    name = sh(["dpkg-deb", "-f", str(debs[0]), "Package"]).strip()
    if name != "safexslt" + SUFFIX:
        sys.exit(f"the package is called {name}")
    Path("/tmp/t").mkdir()
    Path("/tmp/t/s.xsl").write_text(STYLE)
    Path("/tmp/t/i.xml").write_text(INPUT)
    Path("/tmp/t/m.xsl").write_text(MISTAKE)
    php = next(Path("/usr/lib/php").glob("*/xsl.so"))
    lxml = next(Path("/usr/lib/python3/dist-packages/lxml").glob("etree.*.so"))
    programs = {"php": (php, ["php8.3", "-r", PHP]), "lxml": (lxml, ["/usr/bin/python3", "-c", PYTHON]),
                "xmlstarlet": (Path("/usr/bin/xmlstarlet"), ["xmlstarlet", "tr", "/tmp/t/s.xsl", "-s", "p=q", "/tmp/t/i.xml"])}
    ours = {so: build_id(Path(f"/ours/{so}")) for so in LIBRARIES}
    env = {k: v for k, v in os.environ.items() if k != "LD_LIBRARY_PATH"}
    problems = []

    def check(when: str, want_ours: bool) -> None:
        for host, (binary, cmd) in programs.items():
            linked = subprocess.run(["ldd", str(binary)], env=env, capture_output=True, text=True).stdout
            for so in LIBRARIES:
                m = re.search(rf"^\s*{re.escape(so)} => (\S+) ", linked, re.M)
                is_ours = bool(m and Path(m[1]).exists() and build_id(Path(m[1])) == ours[so])
                if m and is_ours != want_ours:
                    problems.append(f"{when}: {host} loads {m[1]}, {'not ours' if want_ours else 'still ours'}")
                if not m:
                    problems.append(f"{when}: {host} finds no {so}")
            r = subprocess.run(cmd, env=env, capture_output=True, text=True, errors="replace", timeout=60)
            if r.returncode or "".join(r.stdout.split()) != "".join(WANT.split()):
                problems.append(f"{when}: {host} answers exit {r.returncode}: {r.stdout[-500:]!r} {r.stderr[-800:]!r}")

    check("before", False)
    sh(["dpkg", "-i", str(debs[0])])
    check("installed", True)
    for variable in (None, "exact", "fixed"):
        e = env if variable is None else {**env, "SAFEXSLT_MODE": variable}
        got = subprocess.run(["xmlstarlet", "tr", "/tmp/t/m.xsl", "/tmp/t/i.xml"], env=e, capture_output=True, text=True).stdout.strip()
        if got != ANSWERS[variable or MODE]:
            problems.append(f"SAFEXSLT_MODE={variable}: {got!r}")
    sh(["dpkg", "--purge", name])
    check("removed", False)
    (OUT / "deb.json").write_text(json.dumps({"package": debs[0].name, "problems": problems}, indent=1))
    print("\n".join(problems) or f"{debs[0].name}: PHP, lxml and xmlstarlet use ours while it is installed, and the system's library again after removal")
    return 1 if problems else 0


def tarball() -> int:
    for old in OUT.glob("*.tar.gz"):
        old.unlink()
    sh(["bash", str(PKG / "linux/tarball.sh"), "/ours", str(OUT), MODE])
    built = list(OUT.glob("*.tar.gz"))
    if len(built) != 1:
        sys.exit(f"tarball.sh must write exactly one .tar.gz, not {len(built)}")
    top, judge = Path("/tmp/unpacked"), Path("/opt/judge")
    top.mkdir()
    sh(["tar", "xzf", str(built[0]), "-C", str(top)])
    prefix = next(top.iterdir())
    if not prefix.name.startswith(f"safexslt{SUFFIX}-0") and not prefix.name.startswith(f"safexslt{SUFFIX}-1"):
        sys.exit(f"the folder is called {prefix.name}")
    problems = []
    env = {**os.environ, "PKG_CONFIG_PATH": f"{prefix}/lib/pkgconfig:{judge}/lib/pkgconfig"}
    flags = {"pkg-config": sh(["pkg-config", "--cflags", "--libs", "libexslt", "libxslt"], env=env).split(),
             "xslt-config": sh([str(prefix / "bin/xslt-config"), "--cflags", "--libs"]).split() + ["-lexslt", f"-I{judge}/include/libxml2", f"-L{judge}/lib"]}
    if sh([str(prefix / "bin/xslt-config"), "--version"]) != sh([str(judge / "bin/xslt-config"), "--version"]):
        problems.append("xslt-config --version")
    work = Path("/tmp/work")
    work.mkdir()

    def compare(name: str, cmd: list[str]) -> None:
        got = {}
        for side, folder in (("real", judge / "lib"), ("ours", prefix / "lib")):
            e = {**os.environ, "LD_LIBRARY_PATH": f"{folder}:{judge}/lib"}
            loaded = re.findall(r"libe?xslt\.so\.\d => (\S+)", sh(["ldd", cmd[0]], env=e))
            if not loaded or any(Path(p).parent.resolve() != folder.resolve() for p in loaded):
                problems.append(f"{name}: the {side} run loads {loaded}")
            r = subprocess.run(cmd, cwd=work, env=e, capture_output=True, timeout=120)
            got[side] = (r.returncode, r.stdout)
        if got["real"] != got["ours"] or got["real"][0]:
            problems.append(f"{name}: exit {got['real'][0]} and {got['ours'][0]}, {len(got['real'][1])} and {len(got['ours'][1])} bytes")

    for tool, options in flags.items():
        for program in ("basic", "exslt", "version", "context_fields"):
            exe = work / f"{program}-{tool}"
            sh(["cc", "-w", str(REPO / f"harness/capi/tests/{program}.c"), "-o", str(exe), *options, "-lxml2"])
            compare(exe.name, [str(exe)])
    (work / "s.xsl").write_text(STYLE)
    (work / "i.xml").write_text(INPUT)
    compare("xsltproc", [str(judge / "bin/xsltproc"), "--stringparam", "p", "q", "s.xsl", "i.xml"])
    (work / "m.xsl").write_text(MISTAKE)
    for variable in ("", "exact", "fixed"):
        e = {**os.environ, "LD_LIBRARY_PATH": f"{prefix / 'lib'}:{judge}/lib", "SAFEXSLT_MODE": variable}
        got = sh([str(judge / "bin/xsltproc"), "m.xsl", "i.xml"], cwd=work, env=e).strip()
        if got != ANSWERS[variable or MODE]:
            problems.append(f"SAFEXSLT_MODE={variable}: {got!r}")
    (OUT / "tarball.json").write_text(json.dumps({"package": built[0].name, "problems": problems}, indent=1))
    print("\n".join(problems) or f"{built[0].name}: C programs built with it and the real xsltproc give the real libraries' output")
    return 1 if problems else 0


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    try:
        sys.exit({"wheel": wheel, "deb": deb, "tarball": tarball}[WHAT]())
    finally:
        if os.getuid() == 0:  # deb: the next run is somebody else's and must be able to replace these files
            sh(["chown", "-R", os.environ["OWNER"], str(OUT)])
