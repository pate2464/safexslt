//! XPath 1.0 engine (<https://www.w3.org/TR/1999/REC-xpath-19991116/>) with the behaviour of libxml2 2.11.9.
//!
//! [`parser::parse`] turns text into an [`ast::Expr`]; [`eval::Evaluator`] runs it and answers a [`value::Value`]. The evaluator reaches
//! nodes, functions, variables and prefixes only through the traits in [`eval`], so it knows nothing about XML files or XSLT.
//!
//! See ARCHITECTURE.md in the repository root for how the crates fit together.

// `expect` stays possible: its text says why the value is always there.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

pub mod ast;
pub mod chvalid;
pub mod depth;
pub mod eval;
pub mod lexer;
pub mod mode;
pub mod parser;
pub mod rawbytes;
pub mod value;
