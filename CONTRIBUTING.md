# Contributing

The goal is simple to state: **the same output as libxslt, byte for byte.** When the XSLT specification and libxslt disagree, libxslt
wins.

## Report a difference
Open a bug with the smallest stylesheet and input that show it, and the output of the real `xsltproc`. No Rust needed.

## Set up
You need Rust 1.85 or later and [uv](https://docs.astral.sh/uv/).

**Windows** (also Visual Studio 2022 Build Tools with CMake, to build the real libxslt):
```powershell
powershell -ExecutionPolicy Bypass -File scripts\fetch-testsuites.ps1
uv run --project harness python harness/corpus/fetch.py
uv run --project harness python harness/capi/build.py
cargo build --release -p sxsltproc -p safexslt-capi
uv run --project harness python harness/difftest.py
```

**Linux** (Ubuntu 24.04, or the same in WSL). `setup.sh` installs packages and builds the real libxslt in `/opt/judge`:
```sh
sudo bash harness/linux/setup.sh "$USER"
bash harness/linux/run.sh difftest --suite own
```
`run.sh` works on a copy in `~/safexslt-linux`. The libxslt and Xalan test files are fetched by the Windows script; the
`linux` job in `.github/workflows/ci.yml` shows the same steps for Linux.

Useful options: `--suite general --show 3`, `--case own/<name>`. Reports about failing cases are in `reports/run/failures/`.

## Add a test case
Make a folder `tests/cases/<short-name>/` with `style.xsl` and `input.xml`. Optional: `params.json`
(`[["stringparam", "name", "value"]]`) and `options.json` (`["--html"]`). There is no expected output to write: the real `xsltproc`
provides it every time.

## Code style
[How to read this code](docs/guide/reading-the-code.md) is the place to start, and [ARCHITECTURE.md](ARCHITECTURE.md) shows where things are. `rustfmt` and clippy decide the rest.
- **Comments say why**, not what. Where behaviour is copied, cite the C source as `file.c:line` (libxslt 1.1.45, libxml2 2.11.9).
- **Public items have a doc comment** that says what they do, in the first line.
- **Small files:** at most 2,000 lines per file, not counting its tests. A file that is already larger may grow by at most 200 lines per
  change. Add a module instead of growing a big file, and list it in `ARCHITECTURE.md`.
- **Tests sit next to the code,** or in a `tests.rs` submodule when they make the file hard to read.

Older code doesn't follow all of this yet; there is no need to clean up what you don't touch.

## Before you open a pull request
- `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace --exclude safexslt-capi --exclude safexslt-exslt-capi` are clean.
- The comparison shows no new failures, and your change has a unit test or a case.
- No `unsafe` outside `crates/safexslt-capi` and `crates/safexslt-exslt-capi`, no new C dependencies, and only MIT, Apache or BSD licensed crates.
- Never special-case a test file or its name.

`harness/gate.py` is the maintainer's full check. It needs Windows with WSL, so you don't have to run it.

## Larger changes
Open an issue first, so that nobody does the work twice. Keep pull requests small. `harness/`, `.github/` and `reports/baseline*.json`
decide what counts as passing: change them in a pull request of their own. [CHANGELOG.md](CHANGELOG.md) is the readable history.

Contributions are licensed as MIT OR Apache-2.0, like the project.
