# safexslt-xpath

The XPath 1.0 engine of [`safexslt`](https://crates.io/crates/safexslt), without `unsafe` code and without dependencies. It answers like
the one of libxml2 2.11.9.

It works on any tree that implements its `Tree` trait. The interface serves safexslt and can change with every version: to transform
documents, use `safexslt`.

MIT or Apache-2.0, your choice.
