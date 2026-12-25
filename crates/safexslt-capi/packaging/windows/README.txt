safexslt @VERSION@ for Windows (64-bit)

libxslt.dll and libexslt.dll in bin\ replace the files of the same name from
libxslt 1.1.45. They are written in Rust. This is a test version: keep a copy
of the files you replace.

@MODE@

Use them
  Copy both files over the ones your program loads. They need libxml2.dll in
  the same folder, which is not part of this package: your program already has
  one. The libraries are tested with libxml2 2.11.9. libxml2 2.14 and later
  have another binary interface and will not work.
  They also need the Microsoft Visual C++ runtime (VCRUNTIME140.dll).

Build a program with them
  include\  the headers of libxslt 1.1.45
  lib\      the import libraries libxslt.lib and libexslt.lib

Licences
  safexslt: MIT or Apache-2.0, your choice. The headers are libxslt's, under
  the MIT licence. The texts are in licenses\.
