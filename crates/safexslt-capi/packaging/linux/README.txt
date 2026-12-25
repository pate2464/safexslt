safexslt @VERSION@ for Linux (x86-64, glibc @GLIBC@ or later)

lib/libxslt.so.1 and lib/libexslt.so.0 replace the libraries of the same name
from libxslt 1.1.45. They are written in Rust. This is a test version.

@MODE@

Try them with one program, without installing anything
  LD_LIBRARY_PATH=/path/to/this/folder/lib program

  They need libxml2.so.2, which is not part of this package: every program that
  uses libxslt has it already. They are tested with libxml2 2.11.9 and with
  Ubuntu's 2.9.14. libxml2 2.14 and later have another binary interface
  (libxml2.so.16) and are not supported.

Build a program with them
  PKG_CONFIG_PATH=/path/to/this/folder/lib/pkgconfig pkg-config --cflags --libs libxslt
  or bin/xslt-config --cflags --libs

Licences
  safexslt: MIT or Apache-2.0, your choice. The headers are libxslt's, under
  the MIT licence. The texts are in share/doc/safexslt/.
