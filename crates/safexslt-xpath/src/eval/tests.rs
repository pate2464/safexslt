//! Unit tests of `eval.rs` and its modules.

mod axes;
mod compare;
mod functions;
mod general;
mod stack_model;

use super::*;
use crate::parser::parse;
use crate::value::PRIMARY_DOC;
use std::sync::atomic::{AtomicUsize, Ordering};

// ---- fake tree -------------------------------------------------------

struct FakeNode {
    kind: Kind,
    name: String,
    value: Option<String>,
    parent: Option<NodeRef>,
    children: Vec<NodeRef>,
    attrs: Vec<NodeRef>,
    ns_defs: Vec<NodeRef>,
    ns: Option<NodeRef>,
}

struct FakeTree {
    nodes: Vec<FakeNode>,
    xml_ns: NodeRef,
    /// ID table for [`Tree::id_element`]: value → the element carrying that
    /// ID (libxml2's `doc->ids` maps value → attribute; id() takes the
    /// parent, so the builder stores the element directly).
    ids: Vec<(String, NodeRef)>,
    /// This tree's document id; [`B::new`] builds primary trees,
    /// [`B::with_doc`] fragment-like trees for the TreeSet tests.
    doc: DocId,
    /// Whether [`Tree::docord`] answers the arena index — the stamp safexslt's
    /// `Document` carries while every build road appends in preorder. OFF by
    /// default: the builder may lay nodes out OUT of document order, and the
    /// docord tests turn it on only for trees built top-down.
    docord: bool,
}

/// The primary document's root node — the context node every test starts
/// from (libxslt evaluates top-level selects at the document node).
const ROOT: NodeRef = NodeRef::primary(0);

impl Tree for FakeTree {
    fn doc_id(&self) -> DocId {
        self.doc
    }
    fn kind(&self, n: NodeRef) -> Kind {
        self.nodes[n.node as usize].kind
    }
    fn name(&self, n: NodeRef) -> String {
        self.nodes[n.node as usize].name.clone()
    }
    fn in_tree_of(&self, _n: NodeRef, f: &mut dyn FnMut(&dyn Tree)) {
        f(self);
    }
    fn string_value(&self, n: NodeRef) -> String {
        let node = &self.nodes[n.node as usize];
        match node.kind {
            Kind::Root | Kind::Element => {
                let mut s = String::new();
                for &c in &node.children {
                    s.push_str(&self.string_value(c));
                }
                s
            }
            _ => node.value.clone().unwrap_or_default(),
        }
    }
    fn root(&self) -> NodeRef {
        NodeRef::new(self.doc, 0)
    }
    fn xml_namespace(&self) -> NodeRef {
        self.xml_ns
    }
    fn parent(&self, n: NodeRef) -> Option<NodeRef> {
        self.nodes[n.node as usize].parent
    }
    fn children(&self, n: NodeRef) -> Vec<NodeRef> {
        self.nodes[n.node as usize].children.clone()
    }
    fn attributes(&self, n: NodeRef) -> Vec<NodeRef> {
        self.nodes[n.node as usize].attrs.clone()
    }
    fn ns_defs(&self, n: NodeRef) -> Vec<NodeRef> {
        self.nodes[n.node as usize].ns_defs.clone()
    }
    fn ns_binding(&self, n: NodeRef) -> Option<NodeRef> {
        self.nodes[n.node as usize].ns
    }
    fn next_sibling(&self, n: NodeRef) -> Option<NodeRef> {
        let p = self.nodes[n.node as usize].parent?;
        let sibs = &self.nodes[p.node as usize].children;
        let pos = sibs.iter().position(|&x| x == n)?;
        sibs.get(pos + 1).copied()
    }
    fn id_element(&self, value: &str) -> Option<NodeRef> {
        self.ids.iter().find(|(v, _)| v == value).map(|(_, n)| *n)
    }
    fn docord(&self, n: NodeRef) -> Option<u32> {
        if self.docord { Some(n.node) } else { None }
    }
}

/// Imperative builder: node 0 is the root, node 1 the predefined `xml` ns.
struct B {
    t: FakeTree,
}

impl B {
    fn new() -> Self {
        Self::with_doc(PRIMARY_DOC)
    }

    /// A builder whose tree carries document id `doc` (anything other than
    /// [`PRIMARY_DOC`] stands in for a result-tree fragment).
    fn with_doc(doc: DocId) -> Self {
        let nodes = vec![
            FakeNode {
                kind: Kind::Root,
                name: String::new(),
                value: None,
                parent: None,
                children: vec![],
                attrs: vec![],
                ns_defs: vec![],
                ns: None,
            },
            FakeNode {
                kind: Kind::Namespace,
                name: "xml".into(),
                value: Some(XML_NAMESPACE_URI.into()),
                parent: None,
                children: vec![],
                attrs: vec![],
                ns_defs: vec![],
                ns: None,
            },
        ];
        B {
            t: FakeTree {
                nodes,
                xml_ns: NodeRef::new(doc, 1),
                ids: vec![],
                doc,
                docord: false,
            },
        }
    }
    fn add(
        &mut self,
        kind: Kind,
        name: &str,
        value: Option<&str>,
        parent: Option<NodeRef>,
    ) -> NodeRef {
        let id = NodeRef::new(self.t.doc, self.t.nodes.len() as u32);
        self.t.nodes.push(FakeNode {
            kind,
            name: name.into(),
            value: value.map(String::from),
            parent,
            children: vec![],
            attrs: vec![],
            ns_defs: vec![],
            ns: None,
        });
        if let Some(p) = parent {
            match kind {
                Kind::Attribute => self.t.nodes[p.node as usize].attrs.push(id),
                Kind::Namespace => self.t.nodes[p.node as usize].ns_defs.push(id),
                _ => self.t.nodes[p.node as usize].children.push(id),
            }
        }
        id
    }
    fn el(&mut self, parent: NodeRef, name: &str) -> NodeRef {
        self.add(Kind::Element, name, None, Some(parent))
    }
    fn txt(&mut self, parent: NodeRef, v: &str) -> NodeRef {
        self.add(Kind::Text, "", Some(v), Some(parent))
    }
    fn attr(&mut self, e: NodeRef, name: &str, v: &str) -> NodeRef {
        self.add(Kind::Attribute, name, Some(v), Some(e))
    }
    fn nsd(&mut self, e: NodeRef, prefix: &str, href: &str) -> NodeRef {
        self.add(Kind::Namespace, prefix, Some(href), Some(e))
    }
    fn bind(&mut self, n: NodeRef, ns: NodeRef) {
        self.t.nodes[n.node as usize].ns = Some(ns);
    }
    /// Register `value` as an ID carried by `elem` (for id() tests).
    fn id(&mut self, value: &str, elem: NodeRef) {
        self.t.ids.push((value.into(), elem));
    }
    /// Turn the docord stamp on: [`Tree::docord`] answers the arena index —
    /// the shape safexslt's `Document` carries while every build road appends
    /// nodes in preorder. Use it only on trees built TOP-DOWN (a parent before
    /// its children, siblings in order), where the arena index IS the preorder
    /// number.
    fn stamped(&mut self) {
        self.t.docord = true;
    }
    fn tree(self) -> FakeTree {
        self.t
    }
}

fn label(t: &FakeTree, n: NodeRef) -> String {
    match t.kind(n) {
        Kind::Root => "root".into(),
        Kind::Element => format!("{}[{}]", t.name(n), t.string_value(n)),
        Kind::Attribute => format!("@{}[{}]", t.name(n), t.string_value(n)),
        Kind::Text => format!("#text[{}]", t.string_value(n)),
        Kind::Namespace => format!("ns[{}]", t.name(n)),
        Kind::Pi => format!("pi[{}]", t.name(n)),
        Kind::Comment => format!("#comment[{}]", t.string_value(n)),
        // No node test yields an entity reference, so this label is never
        // produced — the arm only satisfies the exhaustive match.
        Kind::EntityRef => format!("#entity[{}]", t.name(n)),
    }
}

fn run(t: &FakeTree, expr: &str, pfx: &dyn PrefixResolver) -> Vec<String> {
    let e = parse(expr).unwrap_or_else(|e| panic!("parse {expr:?}: {e:?}"));
    let ev = Evaluator::new(t, pfx);
    match ev.eval(&e, &Context::top(t.root())) {
        Ok(Value::Nodes(ns)) => ns.iter().map(|&n| label(t, n)).collect(),
        Ok(other) => panic!("expected node-set for {expr:?}, got {other:?}"),
        Err(e) => panic!("eval {expr:?}: {e:?}"),
    }
}

/// The CODE a failed evaluation surfaced. A function-call
/// raise now carries the values its arguments left pushed
/// ([`EvalError::StackLeft`]), and these tests are about the code, so the
/// record is unwrapped; the record itself has its own tests below.
fn code(res: Result<Value, EvalError>) -> EvalError {
    res.unwrap_err().unwrap_stack_left().clone()
}

fn run_err(t: &FakeTree, expr: &str, pfx: &dyn PrefixResolver) -> EvalError {
    let e = parse(expr).unwrap_or_else(|e| panic!("parse {expr:?}: {e:?}"));
    let ev = Evaluator::new(t, pfx);
    code(ev.eval(&e, &Context::top(t.root())))
}

/// The record of values a failed evaluation left PUSHED,
/// empty when the raise carries none.
fn run_pushed(t: &FakeTree, expr: &str, pfx: &dyn PrefixResolver) -> Vec<Pushed> {
    let e = parse(expr).unwrap_or_else(|e| panic!("parse {expr:?}: {e:?}"));
    let ev = Evaluator::new(t, pfx);
    ev.eval(&e, &Context::top(t.root()))
        .expect_err(&format!("{expr:?} should error"))
        .pushed()
        .to_vec()
}

fn no_ns() -> MapResolver {
    MapResolver::default()
}

/// The `//.`-family stream walk: a preorder tree walk in DOCUMENT order that
/// bypasses the ext comparator's sort (which inverts a comment following an
/// element under the same parent). The f775 shape pins the order.
#[test]
fn stream_walk_is_a_document_order_tree_walk() {
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    let bb = b.el(a, "b");
    let cx = b.add(Kind::Comment, "", Some("x"), Some(bb));
    let d = b.el(bb, "d");
    let cc = b.add(Kind::Comment, "", Some("c"), Some(a));
    let txt = b.txt(r, "t");
    let t = b.tree();
    let pfx = no_ns();
    let ev = Evaluator::new(&t, &pfx);

    let walk = |from_root: bool, prepend: bool, ctx: NodeRef| -> Vec<NodeRef> {
        match ev.eval(&Expr::StreamWalk { from_root, prepend }, &Context::top(ctx)) {
            Ok(Value::Nodes(ns)) => ns,
            Ok(other) => panic!("expected node-set, got {other:?}"),
            Err(e) => panic!("eval: {e:?}"),
        }
    };

    // from_root: the document node is added first, then every descendant in
    // preorder (xpath.c:13663-13678).
    assert_eq!(
        walk(true, false, ROOT),
        vec![ROOT, r, a, bb, cx, d, cc, txt]
    );
    // from_cur at an element: the context node is EXCLUDED (the walk never
    // pushes the start node), so `r` is absent.
    assert_eq!(walk(false, false, r), vec![a, bb, cx, d, cc, txt]);
    // prepend (a bare `.` alternative): the context node comes FIRST.
    assert_eq!(walk(false, true, r), vec![r, a, bb, cx, d, cc, txt]);
    // a non-element, non-root context answers the EMPTY set (xpath.c:13685-13714).
    assert!(walk(false, false, txt).is_empty());
}

/// A sink that records the codes the engine reported, so the
/// EVAL road's recursion line can be pinned without a transform.
#[derive(Default)]
struct RecordingLog {
    seen: std::cell::RefCell<Vec<EvalError>>,
}

impl EngineLog for RecordingLog {
    fn engine_error(&self, err: &EvalError) {
        self.seen.borrow_mut().push(err.clone());
    }
}

/// A flat `concat("t1", .., "tN")` — the shape `xalan/string/string141`
/// uses with N=1000.
fn concat_call(n: usize) -> Expr {
    let mut s = String::from("concat(");
    for i in 1..=n {
        if i > 1 {
            s.push(',');
        }
        s.push_str(&format!("'t{i}'"));
    }
    s.push(')');
    parse(&s).unwrap_or_else(|e| panic!("parse concat with {n} args: {e:?}"))
}

/// A flat `concat(a, a, .., a)` with N PATH arguments — every argument
/// compiles to a non-`XPATH_OP_VALUE` op, so each carries its own SORT op.
fn path_concat_call(n: usize) -> Expr {
    let mut s = String::from("concat(");
    for i in 1..=n {
        if i > 1 {
            s.push(',');
        }
        s.push('a');
    }
    s.push(')');
    parse(&s).unwrap_or_else(|e| panic!("parse path concat with {n} args: {e:?}"))
}

/// `concat(a, 't2', .., 'tN')` — a PATH first, literals after.
fn concat_path_first(n: usize) -> Expr {
    let mut s = String::from("concat(a");
    for i in 2..=n {
        s.push_str(&format!(",'t{i}'"));
    }
    s.push(')');
    parse(&s).unwrap_or_else(|e| panic!("parse path-first concat with {n} args: {e:?}"))
}

/// `concat('t1', a, 't3', .., 'tN')` — a LITERAL first, a path SECOND.
fn concat_literal_then_path(n: usize) -> Expr {
    let mut s = String::from("concat('t1',a");
    for i in 3..=n {
        s.push_str(&format!(",'t{i}'"));
    }
    s.push(')');
    parse(&s).unwrap_or_else(|e| panic!("parse literal-then-path concat with {n} args: {e:?}"))
}

/// A tree whose root has one child `<a>x</a>` so the path argument `a`
/// matches something.
fn path_tree() -> FakeTree {
    let mut b = B::new();
    let a = b.el(ROOT, "a");
    b.txt(a, "x");
    b.tree()
}

/// `concat((a), (a), .. x N)` — every argument parenthesised.
fn paren_concat_call(n: usize) -> Expr {
    let mut s = String::from("concat(");
    for i in 1..=n {
        if i > 1 {
            s.push(',');
        }
        s.push_str("(a)");
    }
    s.push(')');
    parse(&s).unwrap_or_else(|e| panic!("parse paren concat with {n} args: {e:?}"))
}

/// `concat(. x N)` — every argument the abbreviated self step.
fn dot_concat_call(n: usize) -> Expr {
    let mut s = String::from("concat(");
    for i in 1..=n {
        if i > 1 {
            s.push(',');
        }
        s.push('.');
    }
    s.push(')');
    parse(&s).unwrap_or_else(|e| panic!("parse dot concat with {n} args: {e:?}"))
}

// ---- operators -------------------------------------------------

fn run_val(t: &FakeTree, expr: &str, pfx: &dyn PrefixResolver) -> Value {
    let e = parse(expr).unwrap_or_else(|e| panic!("parse {expr:?}: {e:?}"));
    let ev = Evaluator::new(t, pfx);
    ev.eval(&e, &Context::top(t.root()))
        .unwrap_or_else(|e| panic!("eval {expr:?}: {e:?}"))
}

/// The value-of rendering of the result — exactly what the oracle prints
/// for `<xsl:value-of select="…"/>` (booleans as true/false, numbers via
/// [`crate::value::format_number`]).
fn run_str(t: &FakeTree, expr: &str, pfx: &dyn PrefixResolver) -> String {
    run_val(t, expr, pfx).as_string(&|n: NodeRef| t.string_value(n))
}

/// Evaluate with an explicit [`Context`] instead of [`Context::top`] — for
/// position()/last() proximity bookkeeping and lang()'s context node.
fn run_val_ctx(t: &FakeTree, expr: &str, pfx: &dyn PrefixResolver, ctx: Context) -> Value {
    let e = parse(expr).unwrap_or_else(|e| panic!("parse {expr:?}: {e:?}"));
    let ev = Evaluator::new(t, pfx);
    ev.eval(&e, &ctx)
        .unwrap_or_else(|e| panic!("eval {expr:?}: {e:?}"))
}

/// The oracle's DOC: `<r><a>1</a><a>2</a><b>3</b></r>`.
fn doc_tree() -> FakeTree {
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a");
    b.txt(a1, "1");
    let a2 = b.el(r, "a");
    b.txt(a2, "2");
    let bb = b.el(r, "b");
    b.txt(bb, "3");
    b.tree()
}

/// Counts how many times it is CALLED — the observable for "the arguments are
/// evaluated exactly once". `Arc`+`AtomicUsize` so the `FnTable` entry stays
/// `'static` while the test reads the tally.
struct CountFn(Arc<AtomicUsize>);

impl XsltFunction for CountFn {
    fn call(
        &self,
        _tree: &dyn Tree,
        _state: &FnState,
        _args: &[Value],
    ) -> Result<Value, EvalError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(Value::Number(1.0))
    }
}

// ---- variable/function hooks --------------------------------

/// Variable table keyed (local, ns_uri) → value — the shape libxslt's
/// local stack + globals resolve against (variables.c:1946).
struct VarTable(Vec<((String, Option<String>), Value)>);

impl VarResolver for VarTable {
    fn lookup(&self, name: &str, ns_uri: Option<&str>) -> Result<Option<Value>, EvalError> {
        Ok(self
            .0
            .iter()
            .find(|((n, u), _)| n == name && u.as_deref() == ns_uri)
            .map(|(_, v)| v.clone()))
    }
}

/// Function table keyed (local, ns_uri) → callback — libxml2's
/// `funcHash` shape (xpath.c:4893).
struct FnTable(Vec<(String, Option<String>, Box<dyn XsltFunction>)>);

impl FnResolver for FnTable {
    fn lookup(&self, local: &str, ns_uri: Option<&str>) -> Option<&dyn XsltFunction> {
        self.0
            .iter()
            .find(|(n, u, _)| n == local && u.as_deref() == ns_uri)
            .map(|(_, _, f)| f.as_ref())
    }
}

/// Mimics libxslt's `current()`: the context node as a node-set
/// (functions.c:1073 reads the transform context's node).
struct CurrentFn;

impl XsltFunction for CurrentFn {
    fn call(&self, _tree: &dyn Tree, state: &FnState, _args: &[Value]) -> Result<Value, EvalError> {
        Ok(Value::Nodes(vec![state.node]))
    }
}

/// Echoes the proximity/context bookkeeping — pins that [`FnState`]
/// carries it through to the registered function.
struct PosFn;

impl XsltFunction for PosFn {
    fn call(&self, _tree: &dyn Tree, state: &FnState, _args: &[Value]) -> Result<Value, EvalError> {
        Ok(Value::Str(format!(
            "{}:{}",
            state.proximity_position, state.context_size
        )))
    }
}

/// Returns the string-value of the FIRST argument node — discriminates
/// document order (sorted by `eval_args`) from traversal order.
struct FirstStrFn;

impl XsltFunction for FirstStrFn {
    fn call(&self, tree: &dyn Tree, _state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        match args.first() {
            Some(Value::Nodes(ns)) => match ns.first() {
                Some(&n) => Ok(Value::Str(tree.string_value(n))),
                None => Ok(Value::Str(String::new())),
            },
            _ => Err(EvalError::InvalidType),
        }
    }
}

/// Returns a fixed string — used to prove a resolver registration takes
/// priority over the built-in core function (libxml2's single hash table).
struct ShadowFn;

impl XsltFunction for ShadowFn {
    fn call(
        &self,
        _tree: &dyn Tree,
        _state: &FnState,
        _args: &[Value],
    ) -> Result<Value, EvalError> {
        Ok(Value::Str("shadow".into()))
    }
}

// ---- The two context nodes ------------------------------------

/// Reads [`FnState::xslt_node`] — libxslt's `tctxt->node`, the node
/// `current()` answers (functions.c:1073).
struct XsltNodeStrFn;

impl XsltFunction for XsltNodeStrFn {
    fn call(&self, tree: &dyn Tree, state: &FnState, _args: &[Value]) -> Result<Value, EvalError> {
        Ok(Value::Str(tree.string_value(state.xslt_node)))
    }
}

/// Reads [`FnState::node`] — libxml2's `xpctxt->node`, the node
/// `generate-id()` with no argument reads (functions.c:722).
struct CtxNodeStrFn;

impl XsltFunction for CtxNodeStrFn {
    fn call(&self, tree: &dyn Tree, state: &FnState, _args: &[Value]) -> Result<Value, EvalError> {
        Ok(Value::Str(tree.string_value(state.node)))
    }
}

// ---- multi-tree dispatch: TreeRegistry / TreeSet -----------------

/// A registry over owned fake trees, keyed by [`Tree::doc_id`] — the shape
/// the XSLT layer's fragment list and `document()` take.
struct Reg {
    trees: Vec<FakeTree>,
}

impl TreeRegistry for Reg {
    fn with_tree<R>(&self, doc: DocId, f: impl FnOnce(&dyn Tree) -> R) -> R {
        for t in &self.trees {
            if t.doc == doc {
                return f(t);
            }
        }
        panic!("unregistered doc {doc}");
    }
}

/// Primary `/r[text()]` (doc 0) + fragment `/f[text()]` (doc 7):
/// node 0 = root, 1 = xml ns, 2 = the element, 3 = the text.
fn two_trees() -> (FakeTree, Reg) {
    let mut pb = B::new();
    let pr = pb.el(ROOT, "r");
    pb.txt(pr, "primary");
    let mut fb = B::with_doc(7);
    let fr = fb.el(NodeRef::new(7, 0), "f");
    fb.txt(fr, "frag");
    let primary = pb.tree();
    let reg = Reg {
        trees: vec![fb.tree()],
    };
    (primary, reg)
}
