# Security policy

safexslt is a **beta**: it is fuzzed every night, but nobody has audited it yet. A stylesheet is a program. When it comes from somebody you
don't trust, limit its time and memory, and forbid files and the network (`--nonet`, `--nowrite`, or a loader of your own in Rust).

## Supported versions
The latest release gets security fixes.

## Report a vulnerability
Please don't open a public issue. Use GitHub's private reporting: on the repository page, open **Security**, then
**Report a vulnerability**. Include the stylesheet, the input, the command or program you used, your platform and what happened.

This is a small project without a guaranteed response time.

## What counts
- Memory corruption, anywhere. In `safexslt-capi` this includes misuse of the host's libxml2 objects.
- A crash, abort, endless loop or runaway memory use caused by a stylesheet, a document or an XPath expression.
- Reading or writing files, creating directories or using the network where the options or the host's security settings forbid it.

A wrong result without a security effect is a normal bug: please open an issue.

## Known limits
- A panic inside the C library is caught at the exported function. Running out of memory or stack ends the program that loaded it.
- The limits against hostile input (entity expansion, deep nesting, recursion depth) match libxslt's checks.
  One known divergence: on `--huge` input nested thousands of levels deep, we and libxslt crash at different depths,
  in opposite directions per platform. Normal-depth input is not affected.
- The C library works on the host's C libxml2. Bugs in libxml2 itself belong to that project.
- Like `xsltproc`, a stylesheet can read local files with `document()` and write them with `xsl:document` or `exsl:document`.
  `--nowrite`, `--nomkdir`, `--writesubtree` and `--nonet` restrict this.
