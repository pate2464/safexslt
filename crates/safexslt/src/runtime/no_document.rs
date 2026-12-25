//! Expressions of a C host that are evaluated before its context has a document or a node.
//!
//! In C the document and the context node are NULL then: `/` and `.` are empty node-sets (xpath.c:8436 and :13078).
//! The engine always has a document, so the paths of the expression are replaced instead.

use safexslt_xpath::ast::{Basis, Expr, NodeTest, Path, Step};
use safexslt_xpath::lexer::{Axis, NodeType};

/// The expression with nothing where it starts from the document or from the context node. A predicate has the
/// context node of its step, so it stays.
pub(super) fn without_document(expr: Expr) -> Expr {
    without(expr, false)
}

/// The expression with nothing where it starts from the context node. What starts from the document stays.
pub(super) fn without_node(expr: Expr) -> Expr {
    without(expr, true)
}

/// The body of both.
fn without(expr: Expr, has_document: bool) -> Expr {
    let all = |list: Vec<Expr>| list.into_iter().map(|e| without(e, has_document)).collect();
    let inner = |expr: Box<Expr>| Box::new(without(*expr, has_document));
    match expr {
        Expr::Or(a, b) => Expr::Or(inner(a), inner(b)),
        Expr::And(a, b) => Expr::And(inner(a), inner(b)),
        Expr::Equal { lhs, rhs, eq } => Expr::Equal {
            lhs: inner(lhs),
            rhs: inner(rhs),
            eq,
        },
        Expr::Relational { lhs, rhs, op } => Expr::Relational {
            lhs: inner(lhs),
            rhs: inner(rhs),
            op,
        },
        Expr::Additive { lhs, rhs, plus } => Expr::Additive {
            lhs: inner(lhs),
            rhs: inner(rhs),
            plus,
        },
        Expr::Multiplicative { lhs, rhs, op } => Expr::Multiplicative {
            lhs: inner(lhs),
            rhs: inner(rhs),
            op,
        },
        Expr::Unary { expr, negate } => Expr::Unary {
            expr: inner(expr),
            negate,
        },
        Expr::Union(a, b) => Expr::Union(inner(a), inner(b)),
        Expr::Path(Path {
            basis: Basis::Expr(start),
            steps,
        }) => Expr::Path(Path {
            basis: Basis::Expr(inner(start)),
            steps,
        }),
        Expr::Path(path) if has_document && matches!(path.basis, Basis::Root) => Expr::Path(path),
        Expr::StreamWalk {
            from_root: true, ..
        } if has_document => expr,
        Expr::Path(path) => nothing(path.steps),
        Expr::StreamWalk { .. } => nothing(Vec::new()),
        Expr::Filter { target, predicates } => Expr::Filter {
            target: inner(target),
            predicates,
        },
        Expr::Grouped(expr) => Expr::Grouped(inner(expr)),
        // `current()` is the context's node, which is not there either (functions.c:792-803).
        Expr::Function { name, args }
            if name.prefix.is_none() && name.local == "current" && args.is_empty() =>
        {
            nothing(Vec::new())
        }
        // Without an argument they take the context node (xpath.c:8665, :8724, :8783, :8877, :8906, :9248, :9505).
        Expr::Function { name, args } if name.prefix.is_none() && args.is_empty() => {
            match &*name.local {
                "string" | "normalize-space" | "name" | "local-name" | "namespace-uri" => {
                    Expr::Literal(String::new())
                }
                "string-length" | "number" => Expr::Number(0.0),
                _ => Expr::Function { name, args },
            }
        }
        Expr::Function { name, args } => Expr::Function {
            name,
            args: all(args),
        },
        Expr::StreamDocOrder { inner: body } => Expr::StreamDocOrder { inner: inner(body) },
        Expr::Variable(_) | Expr::Literal(_) | Expr::Number(_) => expr,
    }
}

/// The path from the parent of the document, which has none. The steps stay: a wrong prefix in them is an error also
/// when there are no nodes (xpath.c:12011).
fn nothing(mut steps: Vec<Step>) -> Expr {
    let parent = Step {
        axis: Axis::Parent,
        test: NodeTest::Type(NodeType::Node),
        predicates: Vec::new(),
    };
    steps.insert(0, parent);
    Expr::Path(Path {
        basis: Basis::Root,
        steps,
    })
}
