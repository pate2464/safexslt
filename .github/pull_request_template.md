## What and why

## How it was checked
- [ ] `cargo fmt`, `cargo clippy ... -D warnings` and `cargo test` are clean
- [ ] The comparison with the real `xsltproc` shows no new failures (Windows or Linux: which?)
- [ ] A unit test or a `tests/cases/` case covers the change
- [ ] No change to `harness/`, `.github/` or `reports/baseline*.json`, or this pull request does only that
