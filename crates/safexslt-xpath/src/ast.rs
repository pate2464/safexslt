//! XPath 1.0 abstract syntax tree.
//!
//! The tree mirrors the grammar productions of the XPath 1.0 spec (`docs/spec/xpath-1.0.txt`
//! [1]..[38]) and the structure libxml2 2.11.9's hand-written compiler builds (`third_party` is
//! 2.16 — VERSION SPLIT lesson; the 2.11.9 `xpath.c` is at `xpath.c`). libxml2 compiles to a flat
//! opcode array (`xmlXPathCompExpr`); we build a tree instead, which is equivalent for evaluation
//! and far easier to test. Every production keeps its spec number in the doc comment.
//!
//! Abbreviated forms are expanded the way libxml2 expands
//! them: * `.`  → NO step at all       (spec [12]. libxml2's `xmlXPathCompStep`
//!   (xpath.c:11265-11267) pushes nothing, because the path's basis op `XPATH_OP_NODE` (:10653)
//!   already IS the context node — semantically the same as `self::node()`, but one compiled op
//!   SHALLOWER, which is what the eval-depth model measures.
//! * `..` → `parent::node()`    (libxml2 pushes `COLLECT(AXIS_PARENT, NODE)`).
//! * `//` → an inserted `descendant-or-self::node()` step (libxml2 pushes
//!   `COLLECT(AXIS_DESCENDANT_OR_SELF, NODE)` then continues the path).
//! * `@name` → `attribute::name` (spec [13] AbbreviatedAxisSpecifier).

use crate::lexer::{Axis, NameTest, NodeType, QName};

/// [7] NodeTest ::= NameTest | NodeType '(' ')' | 'processing-instruction' '(' Literal ')'.
///
/// The lexer already resolved a node-test position into [`NameTest`] or
/// [`NodeType`]; this enum just tags which.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeTest {
    /// [37] NameTest ::= `*` | NCName ':' '*' | QName.
    Name(NameTest),
    /// [38] NodeType ::= comment | text | node | processing-instruction.
    Type(NodeType),
}

/// [4] Step ::= AxisSpecifier NodeTest Predicate* | AbbreviatedStep.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub axis: Axis,
    pub test: NodeTest,
    /// [8] Predicate ::= '[' PredicateExpr ']' — zero or more, applied in order.
    pub predicates: Vec<Expr>,
}

/// Where a location path starts evaluating from.
#[derive(Debug, Clone, PartialEq)]
pub enum Basis {
    /// Absolute location path (`/...` or `//...`): the document root node.
    Root,
    /// Relative location path: the context node.
    Context,
    /// [19] `FilterExpr '/' RelativeLocationPath` — the filtered node-set.
    Expr(Box<Expr>),
}

/// [1]/[2]/[3] LocationPath: a basis node-set plus the steps applied to it.
/// `//` separators appear as an explicit `descendant-or-self::node()` step in
/// [`Step`], exactly as libxml2 compiles them.
///
/// `steps` MAY BE EMPTY: a bare `/` (the root node) and a bare `.` (the context
/// node) compile to the basis op and nothing else, because libxml2's
/// `xmlXPathCompStep` pushes no op for `.` (:11265-11267). An explicit
/// `self::node()` is a real step and is NOT empty — the two differ by one
/// compiled op.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    pub basis: Basis,
    pub steps: Vec<Step>,
}

/// A full XPath expression. Variant names follow the spec production that
/// builds them.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// [21] OrExpr ::= AndExpr | OrExpr 'or' AndExpr.
    Or(Box<Expr>, Box<Expr>),
    /// [22] AndExpr ::= EqualityExpr | AndExpr 'and' EqualityExpr.
    And(Box<Expr>, Box<Expr>),
    /// [23] EqualityExpr: '=' (`eq == true`) or '!=' (`eq == false`).
    Equal {
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        eq: bool,
    },
    /// [24] RelationalExpr: '<' '<=' '>' '>='.
    Relational {
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        op: RelOp,
    },
    /// [25] AdditiveExpr: '+' (`plus == true`) or '-' (`plus == false`).
    Additive {
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        plus: bool,
    },
    /// [26] MultiplicativeExpr: `*` 'div' 'mod'.
    Multiplicative {
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        op: MulOp,
    },
    /// [27] UnaryExpr ::= '-' UnaryExpr. `negate` is the parity of the '-' run
    /// (libxml2 `XPATH_OP_PLUS` value 2 = flip sign, value 3 = identity / cast
    /// to number, so `--x` is a number cast, not a double negation).
    Unary { expr: Box<Expr>, negate: bool },
    /// [18] UnionExpr ::= PathExpr | UnionExpr '|' PathExpr.
    Union(Box<Expr>, Box<Expr>),
    /// [19] PathExpr.
    Path(Path),
    /// [20] FilterExpr ::= PrimaryExpr | FilterExpr Predicate.
    Filter {
        target: Box<Expr>,
        predicates: Vec<Expr>,
    },
    /// [15] PrimaryExpr ::= '(' Expr ')'. The parentheses have no effect on the VALUE of the
    /// expression, but libxml2's COMPILER keeps them: every group is compiled through
    /// `xmlXPathCompileExpr(ctxt, 1)` (xpath.c:10414-10417), which pushes its own `XPATH_OP_SORT`
    /// (:10950-10957) around a body that is not a bare `XPATH_OP_VALUE`. That extra op is one
    /// eval-depth level, so the wrapper is kept in the AST for the depth model.
    Grouped(Box<Expr>),
    /// [15] PrimaryExpr ::= VariableReference.
    Variable(QName),
    /// [15] PrimaryExpr ::= Literal.
    Literal(String),
    /// [15] PrimaryExpr ::= Number.
    Number(f64),
    /// [15] PrimaryExpr ::= FunctionCall.
    Function { name: QName, args: Vec<Expr> },
    /// The XPATH_STREAMING road's answer for a `//.`-shaped expression.
    ///
    /// `xmlXPathCtxtCompile` (xpath.c:14196) tries `xmlXPathTryStreamCompile`
    /// (:14038-14106) BEFORE the hand parser; when every `|` alternative
    /// stream-compiles and one of them resolves to ANY node (the `//.` special
    /// case, pattern.c:1631-1666), the compiled expression carries NO ops at
    /// all and `xmlXPathRunEval` evaluates it with `xmlXPathRunStreamEval`
    /// (:13881-13913) — a preorder tree walk in DOCUMENT order, never the ext
    /// sorted node-set the normal road produces. That is why the judge keeps
    /// `<!--c-->` AFTER `<d/>` for `copy-of select="//."` while inverting it for
    /// `//node()`: the latter contains `(` and so never stream-compiles.
    ///
    /// `from_root` picks the walk's start: true begins at the document node and
    /// ADDS it (the "//." document push, pattern.c:1876-1884); false begins at
    /// the context node and EXCLUDES it (the walk never pushes the start), and
    /// a context node that is not element/document/document-fragment/html
    /// answers the EMPTY set (xpath.c:13685-13714). `prepend` adds the context
    /// node (or the document node) FIRST — the min_depth == 0 special case for a
    /// bare `.` alternative (xpath.c:13663-13678); it can only be true when
    /// `from_root` is false, because a bare `.` alternative is current-kind and
    /// kinds may not mix (pattern.c:2395-2405).
    StreamWalk { from_root: bool, prepend: bool },
    /// The XPATH_STREAMING road's answer for a MULTI-step ANY expression
    /// (`//a//.`, pattern.c:1631-1666 — the `//` flag lets a named step be
    /// followed by the ANY_NODE step), or a UNION that contains one
    /// (`//a//.|//b//.`, `//a//.|//b`): once one branch is a multi-step ANY the
    /// whole pattern stream-compiles, so the judge evaluates all of it with
    /// `xmlXPathRunStreamEval` (xpath.c:13625-13850) — a DOCUMENT-order walk —
    /// but the pattern is not the single ANY_NODE step, so it is not the full
    /// preorder walk. The node SET equals the one the normal road builds (a
    /// union dedups by node identity on both roads); only the ORDER differs, so
    /// [`inner`] (the body parsed normally) is evaluated the normal way and
    /// re-ordered with the plain document-order comparator instead of the ext one.
    StreamDocOrder { inner: Box<Expr> },
}

/// [24] RelationalExpr comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelOp {
    Lt,
    Le,
    Gt,
    Ge,
}

/// [26] MultiplicativeExpr operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MulOp {
    Star,
    Div,
    Mod,
}
