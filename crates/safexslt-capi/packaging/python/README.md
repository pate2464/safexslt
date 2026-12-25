# Python wheel: lxml built with our libraries

The recipe is the function `wheel` in `harness/docker/package.py`. Run it from the repository root, `hosts` first:

```sh
wsl -d Ubuntu-24.04 -- bash harness/linux/run.sh hosts
wsl -d Ubuntu-24.04 -- bash harness/linux/run.sh package wheel
```

It works in a container without a network:

1. `../linux/stage.sh` lays out a prefix with our two libraries, the headers, the pkg-config files and `xslt-config`.
2. lxml 6.0.2 is compiled from source: `WITH_XSLT_CONFIG` names our `xslt-config`, `WITH_XML2_CONFIG` the one of libxml2 2.11.9.
3. The wheel is installed into an empty environment, and lxml's own XSLT tests run with the real library and with ours.

It fails when a test that passes in `hosts` does not pass with the wheel. The wheel and the results are in
`reports/run/linux/hosts/package/`.

The wheel does not contain the libraries: it loads `libxslt.so.1`, `libexslt.so.0` and `libxml2.so.2` from the system or from
`LD_LIBRARY_PATH`. Do not build with lxml's `--auto-rpath`: it writes libxml2's folder into the wheel first, so a real libxslt
lying there would be loaded instead of ours.
