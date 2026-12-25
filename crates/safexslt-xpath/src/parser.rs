//! XPath 1.0 parser: token stream → [`crate::ast::Expr`].
//!
//! A recursive-descent port of libxml2 **2.11.9**'s hand-written compiler (`third_party` is 2.16 —
//! VERSION SPLIT lesson; the 2.11.9 `xpath.c` is at `xpath.c`, cited below as "2.11.9
//! xpath.c:NNNN"). libxml2 scans the input directly with `CUR`/`NXT` lookahead; the lexer already
//! resolved every lexical ambiguity into a token stream, so this parser is a clean descent over
//! [`crate::lexer::Token`] reproducing libxml2's *structural* decisions and its accept/reject
//! behaviour:
//!
//! * the operator precedence chain `Or < And < Equality < Relational <
//!   Additive < Multiplicative < Unary < Union < Path` (spec [14]..[27]);
//! * [`xmlXPathCompPathExpr`] (2.11.9 xpath.c:10529) dispatches a location path
//!   vs a filter expression from the first token — the lexer's resolved tokens
//!   make that decision trivial here;
//! * [`xmlXPathCompLocationPath`] (:11463) / [`xmlXPathCompRelativeLocationPath`]
//!   (:11413) expand `//` into an explicit `descendant-or-self::node()` step;
//! * [`xmlXPathCompStep`] (:11253) handles the abbreviated steps `..` (`parent::`)
//!   and the `@` attribute axis; `.` (:11265-11267) pushes NO op — the basis op
//!   already is the context node;
//! * the trailing-token check mirrors `xmlXPathCtxtCompile` (:14229 `if
//!   (*pctxt->cur != 0)` → XPATH_EXPR_ERROR): leftover tokens are an error.
//!
//! Accept/reject invariant: the parser rejects exactly the expressions libxml2
//! rejects (missing operands, adjacent operands, unclosed `(`, bad predicates,
//! trailing garbage) and accepts exactly what it accepts.

use crate::ast::{Basis, Expr, MulOp, NodeTest, Path, RelOp, Step};
use crate::eval::MAX_RECURSION_DEPTH;
use crate::lexer::{
    Axis, LexError, LexFail, NameTest, NodeType, QName, Token, is_ncname_start, lex_spans,
};

/// Parse error. libxml2 only distinguishes accept/reject, so the variants are
/// diagnostic; names mirror the XPATH_* error codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// A lexical error from the lexer.
    Lex(LexError),
    /// XPATH_EXPR_ERROR — the generic structural error (missing operand,
    /// adjacent operands, unclosed `(`, bad function call, bad node test,
    /// trailing tokens).
    Expr,
    /// XPATH_INVALID_PREDICATE_ERROR — a predicate is not closed by `]`.
    InvalidPredicate,
    /// Trailing tokens after a complete expression (XPATH_EXPR_ERROR at
    /// `xmlXPathCtxtCompile`:14229).
    Trailing,
    /// XPATH_RECURSION_LIMIT_EXCEEDED — the expression nests deeper than
    /// `XPATH_MAX_RECURSION_DEPTH` allows at COMPILE time. libxml2 charges `xpctxt->depth += 10`
    /// per [`xmlXPathCompileExpr`] level (2.11.9 xpath.c:10935) and rejects at the limit
    /// (:10929-10930), so a `select` nested ~100 levels deep is a stylesheet parse error. Without
    /// this the parser just recurses until the stack overflows.
    RecursionLimit,
    /// XPATH_FORBID_VARIABLE_ERROR: a variable where the caller allows none ([`forbid_variables`]).
    ForbiddenVariable,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Lex(e) => write!(f, "{}", e),
            ParseError::Expr => f.write_str("expression error"),
            ParseError::InvalidPredicate => f.write_str("invalid predicate"),
            ParseError::Trailing => f.write_str("trailing tokens"),
            ParseError::RecursionLimit => f.write_str("recursion limit exceeded"),
            ParseError::ForbiddenVariable => f.write_str("variable not allowed here"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Lex + parse + trailing check. The public entry point.
pub fn parse(input: &str) -> Result<Expr, ParseError> {
    parse_located(input).map_err(|le| le.kind)
}

/// Like [`parse`], but the error also carries the byte offset
/// where libxml2 2.11.9's engine raises it (`ctxt->cur` at the `XP_ERROR` site;
/// xpath.c:740-741 hands `int1 = ctxt->cur - ctxt->base` to the error). libxslt
/// prints libxml2's OWN `XPath error : ...` block in front of its diagnostics,
/// and error.c (2.11.9:430-442) anchors the expression/caret lines at that
/// offset — so the position is part of the observable stderr.
pub struct LocatedError {
    /// The diagnostic variant (names mirror the XPATH_* error codes).
    pub kind: ParseError,
    /// The raise offset in bytes: the start of the offending token, the lexer's
    /// failure offset, or `input.len()` when the parser ran out of tokens (and
    /// then the caret block never fires, `int1 < strlen(str1)` being false).
    pub pos: usize,
}

/// Lex + parse + trailing check, keeping the libxml2 raise offset.
pub fn parse_located(input: &str) -> Result<Expr, LocatedError> {
    parse_with(input, false)
}

/// Like [`parse_located`], but `/` may stand before a name that begins with any letter. libxml2's
/// expression parser only knows the ASCII ones there (xpath.c:11478), its pattern parser, which
/// gets the simple paths first, knows all.
pub fn parse_simple_path(input: &str) -> Result<Expr, LocatedError> {
    parse_with(input, true)
}

fn parse_with(input: &str, any_letter: bool) -> Result<Expr, LocatedError> {
    let (mut tokens, spans) = match lex_spans(input) {
        Ok(v) => v,
        Err(fail) => return Err(lexical_error(input, any_letter, fail)),
    };
    let mut parser = Parser {
        tokens: &mut tokens,
        spans: &spans,
        input,
        any_letter,
        pos: 0,
        depth: crate::depth::compile_start(),
    };
    match parser.run() {
        Ok(expr) => Ok(expr),
        Err(kind) => {
            let pos = parser.fail_pos();
            Err(LocatedError { kind, pos })
        }
    }
}

/// The error of an expression with a broken token. libxml2 reads a token where the grammar asks for
/// it, so whatever is wrong with the grammar before that token, or with the token's place, comes
/// first: in `$x'abc` the literal is one operand too many, not an unfinished literal.
fn lexical_error(input: &str, any_letter: bool, fail: LexFail) -> LocatedError {
    let mut tokens = fail.tokens;
    let mut spans = fail.starts;
    let broken = tokens.len();
    // A sound token of the same kind stands in for the broken one. If the parser takes it, the
    // broken one would have been read there.
    let first = input[fail.start..].chars().next();
    tokens.push(match first {
        Some('"' | '\'') => Token::Str(String::new()),
        Some('.' | '0'..='9') => Token::Number(0.0),
        Some('$') => Token::Var(QName {
            prefix: None,
            local: String::new(),
        }),
        Some(c) if is_ncname_start(c) => Token::NameTest(NameTest::All),
        // Nothing starts like this. A comma fits nowhere either, but in a list of arguments, where
        // the error is the same.
        _ => Token::Comma,
    });
    spans.push(fail.start);
    let mut parser = Parser {
        tokens: &mut tokens,
        spans: &spans,
        input,
        any_letter,
        pos: 0,
        depth: crate::depth::compile_start(),
    };
    match parser.run() {
        Err(kind) if parser.pos <= broken => LocatedError {
            kind,
            pos: parser.fail_pos(),
        },
        _ => LocatedError {
            kind: ParseError::Lex(fail.err),
            pos: fail.pos,
        },
    }
}

/// Refuse the variables in an expression, as a compile with `XML_XPATH_NOVAR` does. `parsed` is
/// what compiling `input` gave.
///
/// libxml2 stops at the first thing that is wrong, and at a variable it looks after the name and
/// the blanks behind it (xpath.c:10280-10287). An error before that place is the one reported.
pub fn forbid_variables(
    input: &str,
    parsed: Result<Expr, LocatedError>,
) -> Result<Expr, LocatedError> {
    let end = parsed.as_ref().err().map_or(input.len(), |e| e.pos);
    // The part in front of an error has no lexical error, unless a token was cut off there.
    let Some((tokens, starts)) = input.get(..end).and_then(|text| lex_spans(text).ok()) else {
        return parsed;
    };
    match tokens.iter().position(|t| matches!(t, Token::Var(_))) {
        Some(at) => Err(LocatedError {
            kind: ParseError::ForbiddenVariable,
            pos: starts.get(at + 1).copied().unwrap_or(end),
        }),
        None => parsed,
    }
}

/// libxml2 2.11.9's OWN XPath-engine stderr block for a failed
/// compile: what libxslt's `xmlXPathCompile` prints (a bare `xmlGenericError`,
/// NO context line) in front of its `xsltTransformError` pair. error.c
/// (2.11.9:390-442): the domain channel `XPath ` + level `error : ` + the
/// `xmlXPathErrorMessages[code]` entry; then, when `int1 < 100 && int1 <
/// strlen(str1)` (str1 = the expression, int1 = the raise offset), the
/// expression line and `int1` spaces + `^`.
pub fn libxml_error_block(input: &str, err: &LocatedError) -> Vec<String> {
    error_block(input, err.pos, error_message(&err.kind))
}

/// The MESSAGE HALF of [`libxml_error_block`] — the `xmlXPathErrorMessages[]`
/// entry for a located parse error, on its own.
///
/// A caller that renders the block ITSELF needs the text and the
/// offset, not the finished lines. [`crate::xpointer::XptrRaise`] owns the dump
/// block and is printed by a caller's sink, so the XPointer compile site hands
/// over `(body, pos, text)` and lets the raise build the lines.
pub fn error_text(err: &LocatedError) -> &'static str {
    error_message(&err.kind)
}

/// The SAME block for a raise whose message is NOT a [`ParseError`]
/// variant: the XPointer cascade's own codes
/// ([`crate::xpointer::XptrRaise`], in `safexslt`) go through
/// `xmlXPathErr` (2.11.9 xpath.c:704-756), whose text is a
/// `xmlXPathErrorMessages[]` entry rather than one of our variants. Everything
/// else is identical — the `XPath ` domain channel (error.c:347-348), the
/// `error : ` level (:358-359) and the `str1`/`int1` dump block (:430-442).
pub fn error_block(input: &str, pos: usize, message: &str) -> Vec<String> {
    let mut out = vec![format!("XPath error : {}", message)];
    if pos < 100 && pos < input.len() {
        out.push(input.to_string());
        out.push(format!("{}^", " ".repeat(pos)));
    }
    out
}

/// The `xmlXPathErrorMessages` table entry (2.11.9 xpath.c:604-633) for each of
/// our variants. A too-long name raises XPATH_EXPR_ERROR (xpath.c:9853/9899/
/// 9915), so `NameTooLong` maps to "Invalid expression".
fn error_message(kind: &ParseError) -> &'static str {
    match kind {
        ParseError::Lex(LexError::ExprError)
        | ParseError::Lex(LexError::NameTooLong)
        | ParseError::Expr
        | ParseError::Trailing => "Invalid expression",
        ParseError::Lex(LexError::NumberError) => "Number encoding",
        ParseError::Lex(LexError::UnfinishedLiteral) => "Unfinished literal",
        ParseError::Lex(LexError::StartLiteral) => "Start of literal",
        ParseError::Lex(LexError::VarRefError) => "Expected $ for variable reference",
        ParseError::Lex(LexError::UnclosedNodeType) => "Missing closing curly brace",
        ParseError::InvalidPredicate => "Invalid predicate",
        ParseError::RecursionLimit => "Recursion limit exceeded",
        ParseError::ForbiddenVariable => "Forbidden variable",
    }
}

struct Parser<'a> {
    /// They move into the expression one by one ([`Self::take`]).
    tokens: &'a mut [Token],
    /// Start offset of each token (parallel to `tokens`) — [`Self::fail_pos`].
    spans: &'a [usize],
    /// The expression. Its length is the offset libxml2 raises at when the parser ran out of
    /// tokens (and then the caret block never fires, `int1 < strlen` false).
    input: &'a str,
    /// See [`parse_simple_path`].
    any_letter: bool,
    pos: usize,
    /// libxml2's `xpctxt->depth` analogue: charged `+10` per
    /// [`xmlXPathCompileExpr`] level and rejected at `MAX_RECURSION_DEPTH`. It starts at 0,
    /// except for text that a function compiles with the context of the running evaluation: there
    /// the count of that goes on ([`crate::depth::compile_here`], 2.11.9 xpath.c:14213-14216).
    depth: usize,
}

/// The `descendant-or-self::node()` step libxml2 pushes for every `//`
/// ([`xmlXPathCompRelativeLocationPath`] :11413, `PUSH_LONG_EXPR(COLLECT,
/// AXIS_DESCENDANT_OR_SELF, NODE_TEST_TYPE, NODE_TYPE_NODE)`).
fn descendant_or_self_step() -> Step {
    Step {
        axis: Axis::DescendantOrSelf,
        test: NodeTest::Type(NodeType::Node),
        predicates: Vec::new(),
    }
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    /// The current token itself, not a copy: the parser never goes back. A comma stays in its place.
    fn take(&mut self) -> Option<Token> {
        let token = self.tokens.get_mut(self.pos)?;
        Some(std::mem::replace(token, Token::Comma))
    }

    fn advance(&mut self) {
        self.pos += 1;
    }

    /// The old [`parse`] body: parse + trailing check.
    fn run(&mut self) -> Result<Expr, ParseError> {
        let expr = self.parse_expr()?;
        if self.pos != self.tokens.len() {
            return Err(ParseError::Trailing);
        }
        Ok(expr)
    }

    /// The byte offset libxml2 2.11.9 raises at: `ctxt->cur` — the first
    /// unconsumed character. Every check in the C compiler is preceded by
    /// `SKIP_BLANKS`, so that is the START of the peek token; when the parser
    /// ran out of tokens it is the end of the input.
    fn fail_pos(&self) -> usize {
        match self.peek() {
            Some(_) => self.spans[self.pos],
            None => self.input.len(),
        }
    }

    /// Whether the next token can begin a location step — the token analogue of
    /// libxml2's `IS_ASCII_LETTER(CUR) || CUR=='_' || CUR=='.' || CUR=='@' ||
    /// CUR=='*'` guard (parser.c/xpath.c :11480) before parsing a relative
    /// location path after a `/`.
    fn starts_step(&self) -> bool {
        let other_letter = |at: &usize| self.input[*at..].starts_with(|c: char| !c.is_ascii());
        if !self.any_letter && self.spans.get(self.pos).is_some_and(other_letter) {
            return false;
        }
        matches!(
            self.peek(),
            Some(Token::NameTest(_))
                | Some(Token::NodeType(_))
                | Some(Token::Axis(_))
                | Some(Token::Dot)
                | Some(Token::DotDot)
                | Some(Token::At)
        )
    }

    /// [14] Expr ::= OrExpr. [`xmlXPathCompileExpr`] (2.11.9 xpath.c:10925) is the entry point for
    /// EVERY nested sub-expression — the top level (:14214), each function-call argument (:10372),
    /// each `'(' Expr ')'` group (:10417) and each predicate (:10996/:10998) — and this parser
    /// calls [`parse_expr`] at exactly those four sites, so it is the faithful counterpart. libxml2
    /// charges `xpctxt->depth += 10` per level (:10935) and rejects at `XPATH_MAX_RECURSION_DEPTH`
    /// (:10929-10930) BEFORE charging, so a `select` nested deep enough is a compile (parse)
    /// failure — libxslt's `xsltValueOfComp` then reports "could not compile select expression" and
    /// `style->errors++` fails the load (preproc.c:1248-1254). Nest99 passes, nest100 fails (10·100
    /// = 1000 = the Windows limit). Without the counter the parser just recurses until the stack
    /// overflows (~400 levels).
    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        if self.depth >= MAX_RECURSION_DEPTH {
            return Err(ParseError::RecursionLimit);
        }
        self.depth += 10;
        let result = self.parse_or_expr();
        self.depth -= 10;
        result
    }

    /// The OrExpr body ([14]/[21]), split out so [`parse_expr`] can charge and
    /// refund the depth counter around it.
    fn parse_or_expr(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_and_expr()?;
        while self.peek() == Some(&Token::Or) {
            self.advance();
            let rhs = self.parse_and_expr()?;
            expr = Expr::Or(Box::new(expr), Box::new(rhs));
        }
        Ok(expr)
    }

    /// [22] AndExpr ::= EqualityExpr | AndExpr 'and' EqualityExpr.
    fn parse_and_expr(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_equality_expr()?;
        while self.peek() == Some(&Token::And) {
            self.advance();
            let rhs = self.parse_equality_expr()?;
            expr = Expr::And(Box::new(expr), Box::new(rhs));
        }
        Ok(expr)
    }

    /// [23] EqualityExpr ::= RelationalExpr | EqualityExpr ('='|'!=') RelationalExpr.
    fn parse_equality_expr(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_relational_expr()?;
        loop {
            let eq = match self.peek() {
                Some(Token::Eq) => true,
                Some(Token::Neq) => false,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_relational_expr()?;
            expr = Expr::Equal {
                lhs: Box::new(expr),
                rhs: Box::new(rhs),
                eq,
            };
        }
        Ok(expr)
    }

    /// [24] RelationalExpr ::= AdditiveExpr | RelationalExpr ('<'|'<='|'>'|'>=') AdditiveExpr.
    fn parse_relational_expr(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_additive_expr()?;
        loop {
            let op = match self.peek() {
                Some(Token::Lt) => RelOp::Lt,
                Some(Token::Le) => RelOp::Le,
                Some(Token::Gt) => RelOp::Gt,
                Some(Token::Ge) => RelOp::Ge,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_additive_expr()?;
            expr = Expr::Relational {
                lhs: Box::new(expr),
                rhs: Box::new(rhs),
                op,
            };
        }
        Ok(expr)
    }

    /// [25] AdditiveExpr ::= MultiplicativeExpr | AdditiveExpr ('+'|'-') MultiplicativeExpr.
    fn parse_additive_expr(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_multiplicative_expr()?;
        loop {
            let plus = match self.peek() {
                Some(Token::Plus) => true,
                Some(Token::Minus) => false,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_multiplicative_expr()?;
            expr = Expr::Additive {
                lhs: Box::new(expr),
                rhs: Box::new(rhs),
                plus,
            };
        }
        Ok(expr)
    }

    /// [26] MultiplicativeExpr ::= UnaryExpr | MultiplicativeExpr ('*'|'div'|'mod') UnaryExpr.
    fn parse_multiplicative_expr(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_unary_expr()?;
        loop {
            let op = match self.peek() {
                Some(Token::Star) => MulOp::Star,
                Some(Token::Div) => MulOp::Div,
                Some(Token::Mod) => MulOp::Mod,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_unary_expr()?;
            expr = Expr::Multiplicative {
                lhs: Box::new(expr),
                rhs: Box::new(rhs),
                op,
            };
        }
        Ok(expr)
    }

    /// [27] UnaryExpr ::= UnionExpr | '-' UnaryExpr. The '-' run toggles a
    /// parity flag (libxml2 :10714): an odd run flips the sign, an even run is a
    /// number cast (XPATH_OP_PLUS value 2 vs 3).
    fn parse_unary_expr(&mut self) -> Result<Expr, ParseError> {
        let mut negate = false;
        let mut found = false;
        while self.peek() == Some(&Token::Minus) {
            negate = !negate;
            found = true;
            self.advance();
        }
        let expr = self.parse_union_expr()?;
        if found {
            Ok(Expr::Unary {
                expr: Box::new(expr),
                negate,
            })
        } else {
            Ok(expr)
        }
    }

    /// [18] UnionExpr ::= PathExpr | UnionExpr '|' PathExpr.
    fn parse_union_expr(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_path_expr()?;
        while self.peek() == Some(&Token::Pipe) {
            self.advance();
            let rhs = self.parse_path_expr()?;
            expr = Expr::Union(Box::new(expr), Box::new(rhs));
        }
        Ok(expr)
    }

    /// [19] PathExpr ::= LocationPath | FilterExpr | FilterExpr ('/'|'//') RelativeLocationPath.
    ///
    /// The first token decides the branch (libxml2 :10529 does the same via
    /// ScanName lookahead, which the lexer already resolved): a number, string,
    /// variable, `(` or function starts a FilterExpr; everything else (axis,
    /// `/`, `//`, `@`, `.`, `..`, name test, node type) is a location path.
    fn parse_path_expr(&mut self) -> Result<Expr, ParseError> {
        match self.peek() {
            Some(Token::Number(_))
            | Some(Token::Str(_))
            | Some(Token::Var(_))
            | Some(Token::LParen)
            | Some(Token::Function(_)) => {
                let basis = self.parse_filter_expr()?;
                let mut steps = Vec::new();
                if self.peek() == Some(&Token::Slash) || self.peek() == Some(&Token::SlashSlash) {
                    // `$x// //a` is allowed: the relative path may begin with a `//` of its own
                    // (:10664-10675).
                    if self.peek() == Some(&Token::SlashSlash) {
                        self.advance();
                        steps.push(descendant_or_self_step());
                    }
                    self.parse_relative_location_path(&mut steps)?;
                    return Ok(Expr::Path(Path {
                        basis: Basis::Expr(Box::new(basis)),
                        steps,
                    }));
                }
                // No '/' continuation: the PathExpr IS the FilterExpr (libxml2
                // leaves comp->last as the filter expr's op).
                Ok(basis)
            }
            _ => self.parse_location_path(),
        }
    }

    /// [20] FilterExpr ::= PrimaryExpr | FilterExpr Predicate.
    ///
    /// With no predicate the FilterExpr IS the PrimaryExpr (libxml2 pushes just
    /// the primary op), so we return the bare target — no [`Expr::Filter`] node.
    fn parse_filter_expr(&mut self) -> Result<Expr, ParseError> {
        let target = self.parse_primary_expr()?;
        let mut predicates = Vec::new();
        while self.peek() == Some(&Token::LBracket) {
            predicates.push(self.parse_predicate()?);
        }
        if predicates.is_empty() {
            Ok(target)
        } else {
            Ok(Expr::Filter {
                target: Box::new(target),
                predicates,
            })
        }
    }

    /// [15] PrimaryExpr ::= VariableReference | '(' Expr ')' | Literal | Number | FunctionCall.
    fn parse_primary_expr(&mut self) -> Result<Expr, ParseError> {
        match self.take() {
            Some(Token::Var(q)) => {
                self.advance();
                Ok(Expr::Variable(q))
            }
            Some(Token::LParen) => {
                self.advance();
                let expr = self.parse_expr()?;
                if self.peek() != Some(&Token::RParen) {
                    return Err(ParseError::Expr);
                }
                self.advance();
                // The group keeps its wrapper. libxml2 compiles it
                // through `xmlXPathCompileExpr(ctxt, 1)` (:10414-10417), which
                // pushes a nested `XPATH_OP_SORT` (:10950-10957) — one extra eval
                // level — so [`crate::eval::compiled_op_depth`] needs the marker.
                Ok(Expr::Grouped(Box::new(expr)))
            }
            Some(Token::Number(n)) => {
                self.advance();
                Ok(Expr::Number(n))
            }
            Some(Token::Str(s)) => {
                self.advance();
                Ok(Expr::Literal(s))
            }
            Some(Token::Function(name)) => self.parse_function_call(name),
            _ => Err(ParseError::Expr),
        }
    }

    /// FunctionCall ::= FunctionName '(' [Expr (',' Expr)*] ')'. The lexer emits
    /// the function NAME only; `(`, args and `)` are separate tokens
    /// ([`xmlXPathCompFunctionCall`] :10330).
    fn parse_function_call(&mut self, name: QName) -> Result<Expr, ParseError> {
        self.advance();
        if self.peek() != Some(&Token::LParen) {
            return Err(ParseError::Expr);
        }
        self.advance();
        let mut args = Vec::new();
        // libxml2 :10367 `if (CUR != ')') { while (CUR != 0) { ... } }` — the outer
        // guard is true at EOF too, but the inner loop is bounded by EOF, so
        // `foo(` (EOF right after '(') yields 0 args WITHOUT error. We only enter
        // the arg loop when a token is present and is not ')'.
        if self.peek().is_some() && self.peek() != Some(&Token::RParen) {
            loop {
                let arg = self.parse_expr()?;
                args.push(arg);
                if self.peek() == Some(&Token::RParen) {
                    break;
                }
                if self.peek() != Some(&Token::Comma) {
                    return Err(ParseError::Expr);
                }
                self.advance(); // consume ','
                // libxml2 loops back to `while (CUR != 0)`: EOF after a comma exits
                // cleanly (`foo(1,` compiles as foo(1)), but a ')' re-enters the loop
                // and CompileExpr errors there (`foo(1,)` is rejected).
                if self.peek().is_none() {
                    break;
                }
            }
        }
        // libxml2's trailing NEXT (:10390) consumes ')' but does NOT require it to
        // be present — `foo(` leaves CUR==0 and NEXT is a no-op.
        if self.peek() == Some(&Token::RParen) {
            self.advance();
        }
        Ok(Expr::Function { name, args })
    }

    /// [1]/[2]/[3] LocationPath. An absolute path (`/` or `//` leading) starts
    /// at the document root; a relative path at the context node. The absolute
    /// branch mirrors [`xmlXPathCompLocationPath`] :11463's `while (CUR == '/')`
    /// loop, including its "only parse a relative path if a step follows" guard
    /// (a bare `/` selects the root node; `/1` is trailing garbage).
    fn parse_location_path(&mut self) -> Result<Expr, ParseError> {
        let mut steps = Vec::new();
        if self.peek() == Some(&Token::Slash) || self.peek() == Some(&Token::SlashSlash) {
            while self.peek() == Some(&Token::Slash) || self.peek() == Some(&Token::SlashSlash) {
                if self.peek() == Some(&Token::SlashSlash) {
                    self.advance();
                    steps.push(descendant_or_self_step());
                    self.parse_relative_location_path(&mut steps)?;
                } else {
                    self.advance();
                    if self.starts_step() {
                        self.parse_relative_location_path(&mut steps)?;
                    }
                }
            }
            Ok(Expr::Path(Path {
                basis: Basis::Root,
                steps,
            }))
        } else {
            self.parse_relative_location_path(&mut steps)?;
            Ok(Expr::Path(Path {
                basis: Basis::Context,
                steps,
            }))
        }
    }

    /// [3] RelativeLocationPath ::= Step | RelativeLocationPath ('/'|'//') Step.
    /// Mirrors [`xmlXPathCompRelativeLocationPath`] :11413, including the
    /// optional leading `/` (consumed without a descendant-or-self step) and the
    /// leading `//` (consumed WITH one).
    fn parse_relative_location_path(&mut self, steps: &mut Vec<Step>) -> Result<(), ParseError> {
        if self.peek() == Some(&Token::SlashSlash) {
            self.advance();
            steps.push(descendant_or_self_step());
        } else if self.peek() == Some(&Token::Slash) {
            self.advance();
        }
        self.parse_step(steps)?;
        loop {
            if self.peek() == Some(&Token::SlashSlash) {
                self.advance();
                steps.push(descendant_or_self_step());
                self.parse_step(steps)?;
            } else if self.peek() == Some(&Token::Slash) {
                self.advance();
                self.parse_step(steps)?;
            } else {
                break;
            }
        }
        Ok(())
    }

    /// [4] Step ::= AxisSpecifier NodeTest Predicate* | AbbreviatedStep. Mirrors
    /// [`xmlXPathCompStep`] :11253. `..` pushes `parent::node()`; `.` pushes NOTHING (:11265-11267
    /// just `NEXT; SKIP_BLANKS;`) — the context node is already the path's basis op
    /// (`XPATH_OP_NODE`, :10653), so a `.` step adds no `XPATH_OP_COLLECT` and is one eval-depth
    /// level shallower than an explicit `self::node()` (`.` trips at 997, `self::node()` at 996).
    /// Neither abbreviated form takes predicates.
    fn parse_step(&mut self, steps: &mut Vec<Step>) -> Result<(), ParseError> {
        let (axis, preloaded) = match self.take() {
            Some(Token::Axis(a)) => {
                self.advance();
                if self.peek() != Some(&Token::ColonColon) {
                    return Err(ParseError::Expr);
                }
                self.advance();
                (a, None)
            }
            Some(Token::At) => {
                self.advance();
                (Axis::Attribute, None)
            }
            Some(Token::DotDot) => {
                self.advance();
                steps.push(Step {
                    axis: Axis::Parent,
                    test: NodeTest::Type(NodeType::Node),
                    predicates: Vec::new(),
                });
                return Ok(());
            }
            // `.` pushes no op at all — libxml2's `xmlXPathCompStep`
            // (:11265-11267) is just `NEXT; SKIP_BLANKS;`. The basis op
            // (`XPATH_OP_NODE`, :10653) already IS the context node, so the step
            // is a no-op and must not become a `Step` (it would add a
            // `XPATH_OP_COLLECT` the compiler never emits).
            Some(Token::Dot) => {
                self.advance();
                return Ok(());
            }
            Some(Token::NameTest(nt)) => {
                self.advance();
                (Axis::Child, Some(NodeTest::Name(nt)))
            }
            Some(Token::NodeType(nt)) => {
                self.advance();
                (Axis::Child, Some(NodeTest::Type(nt)))
            }
            _ => return Err(ParseError::Expr),
        };
        let test = match preloaded {
            Some(t) => t,
            None => self.parse_node_test()?,
        };
        let mut predicates = Vec::new();
        while self.peek() == Some(&Token::LBracket) {
            predicates.push(self.parse_predicate()?);
        }
        steps.push(Step {
            axis,
            test,
            predicates,
        });
        Ok(())
    }

    /// [7] NodeTest ::= NameTest | NodeType '(' ')' | 'processing-instruction' '(' Literal ')'.
    /// The lexer already resolved the node-test position, so this just tags the
    /// resolved token ([`xmlXPathCompNodeTest`] :11036).
    fn parse_node_test(&mut self) -> Result<NodeTest, ParseError> {
        match self.take() {
            Some(Token::NameTest(nt)) => {
                self.advance();
                Ok(NodeTest::Name(nt))
            }
            Some(Token::NodeType(nt)) => {
                self.advance();
                Ok(NodeTest::Type(nt))
            }
            _ => Err(ParseError::Expr),
        }
    }

    /// [8] Predicate ::= '[' PredicateExpr ']' ([`xmlXPathCompPredicate`] :10975).
    fn parse_predicate(&mut self) -> Result<Expr, ParseError> {
        if self.peek() != Some(&Token::LBracket) {
            return Err(ParseError::InvalidPredicate);
        }
        self.advance();
        let expr = self.parse_expr()?;
        if self.peek() != Some(&Token::RBracket) {
            return Err(ParseError::InvalidPredicate);
        }
        self.advance();
        Ok(expr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::{NameTest, QName};

    // ---- AST construction helpers -----------------------------------------
    fn q(prefix: Option<&str>, local: &str) -> QName {
        QName {
            prefix: prefix.map(str::to_string),
            local: local.to_string(),
        }
    }

    fn named(local: &str) -> NodeTest {
        NodeTest::Name(NameTest::Named {
            prefix: None,
            local: local.to_string(),
        })
    }

    fn step(axis: Axis, test: NodeTest, predicates: Vec<Expr>) -> Step {
        Step {
            axis,
            test,
            predicates,
        }
    }

    fn child(local: &str) -> Step {
        step(Axis::Child, named(local), vec![])
    }

    fn ctx(steps: Vec<Step>) -> Expr {
        Expr::Path(Path {
            basis: Basis::Context,
            steps,
        })
    }

    fn root(steps: Vec<Step>) -> Expr {
        Expr::Path(Path {
            basis: Basis::Root,
            steps,
        })
    }

    fn desc_self() -> Step {
        step(
            Axis::DescendantOrSelf,
            NodeTest::Type(NodeType::Node),
            vec![],
        )
    }

    fn self_node() -> Step {
        step(Axis::SelfAxis, NodeTest::Type(NodeType::Node), vec![])
    }

    fn parent_node() -> Step {
        step(Axis::Parent, NodeTest::Type(NodeType::Node), vec![])
    }

    fn err(input: &str) {
        assert!(parse(input).is_err(), "expected rejection of {input:?}");
    }

    // ---- simple location paths --------------------------------------------
    #[test]
    fn relative_child_path() {
        assert_eq!(parse("a").unwrap(), ctx(vec![child("a")]));
        assert_eq!(parse("a/b").unwrap(), ctx(vec![child("a"), child("b")]));
        assert_eq!(
            parse("a/b/c").unwrap(),
            ctx(vec![child("a"), child("b"), child("c")])
        );
    }

    #[test]
    fn absolute_paths() {
        assert_eq!(parse("/a").unwrap(), root(vec![child("a")]));
        assert_eq!(parse("/a/b").unwrap(), root(vec![child("a"), child("b")]));
    }

    #[test]
    fn double_slash_expands_to_descendant_or_self() {
        // //a  ==  /descendant-or-self::node()/child::a
        assert_eq!(parse("//a").unwrap(), root(vec![desc_self(), child("a")]));
        // a//b ==  child::a/descendant-or-self::node()/child::b
        assert_eq!(
            parse("a//b").unwrap(),
            ctx(vec![child("a"), desc_self(), child("b")])
        );
        // ///a == /descendant-or-self::node()/child::a  (the extra / is consumed)
        assert_eq!(parse("///a").unwrap(), root(vec![desc_self(), child("a")]));
    }

    #[test]
    fn bare_root_is_valid() {
        // '/' selects the document root node — no steps.
        assert_eq!(parse("/").unwrap(), root(vec![]));
    }

    #[test]
    fn abbreviated_steps() {
        // '.' pushes NO step — libxml2's xmlXPathCompStep (:11265-11267)
        // emits nothing because the basis op already is the context node.
        assert_eq!(parse(".").unwrap(), ctx(vec![]));
        // '..' is parent::node() — a real COLLECT(AXIS_PARENT), :11263
        assert_eq!(parse("..").unwrap(), ctx(vec![parent_node()]));
        // .//a == descendant-or-self::node()/child::a (the leading '.' is dropped)
        assert_eq!(parse(".//a").unwrap(), ctx(vec![desc_self(), child("a")]));
        // ../a == parent::node()/child::a
        assert_eq!(parse("../a").unwrap(), ctx(vec![parent_node(), child("a")]));
        // a '.' in the MIDDLE and at the END is dropped too
        assert_eq!(parse("./a").unwrap(), ctx(vec![child("a")]));
        assert_eq!(parse("a/.").unwrap(), ctx(vec![child("a")]));
        assert_eq!(parse("a/./b").unwrap(), ctx(vec![child("a"), child("b")]));
        // an EXPLICIT self::node() is a real step and stays in the list — it is one compiled op
        // DEEPER than '.' (:11380 pushes its COLLECT), which is exactly the divergence our probes
        // measured (997 vs 996).
        assert_eq!(parse("self::node()").unwrap(), ctx(vec![self_node()]));
        // a bare '/' still has no steps either (basis Root, :10651)
        assert_eq!(parse("/.").unwrap(), root(vec![]));
    }

    #[test]
    fn attribute_axis_abbreviated() {
        assert_eq!(
            parse("@a").unwrap(),
            ctx(vec![step(Axis::Attribute, named("a"), vec![])])
        );
        assert_eq!(
            parse("@*").unwrap(),
            ctx(vec![step(
                Axis::Attribute,
                NodeTest::Name(NameTest::All),
                vec![]
            )])
        );
    }

    #[test]
    fn wildcard_child() {
        assert_eq!(
            parse("*").unwrap(),
            ctx(vec![step(
                Axis::Child,
                NodeTest::Name(NameTest::All),
                vec![]
            )])
        );
    }

    // ---- explicit axes and node tests -------------------------------------
    #[test]
    fn all_thirteen_axes() {
        let axes = [
            (Axis::Ancestor, "ancestor"),
            (Axis::AncestorOrSelf, "ancestor-or-self"),
            (Axis::Attribute, "attribute"),
            (Axis::Child, "child"),
            (Axis::Descendant, "descendant"),
            (Axis::DescendantOrSelf, "descendant-or-self"),
            (Axis::Following, "following"),
            (Axis::FollowingSibling, "following-sibling"),
            (Axis::Namespace, "namespace"),
            (Axis::Parent, "parent"),
            (Axis::Preceding, "preceding"),
            (Axis::PrecedingSibling, "preceding-sibling"),
            (Axis::SelfAxis, "self"),
        ];
        for (axis, name) in axes {
            let expr = parse(&format!("{name}::a")).unwrap();
            assert_eq!(expr, ctx(vec![step(axis, named("a"), vec![])]));
        }
    }

    #[test]
    fn node_type_tests() {
        assert_eq!(
            parse("text()").unwrap(),
            ctx(vec![step(
                Axis::Child,
                NodeTest::Type(NodeType::Text),
                vec![]
            )])
        );
        assert_eq!(
            parse("comment()").unwrap(),
            ctx(vec![step(
                Axis::Child,
                NodeTest::Type(NodeType::Comment),
                vec![]
            )])
        );
        assert_eq!(
            parse("node()").unwrap(),
            ctx(vec![step(
                Axis::Child,
                NodeTest::Type(NodeType::Node),
                vec![]
            )])
        );
        assert_eq!(
            parse("processing-instruction()").unwrap(),
            ctx(vec![step(
                Axis::Child,
                NodeTest::Type(NodeType::Pi(None)),
                vec![]
            )])
        );
        assert_eq!(
            parse("processing-instruction('x')").unwrap(),
            ctx(vec![step(
                Axis::Child,
                NodeTest::Type(NodeType::Pi(Some("x".to_string()))),
                vec![]
            )])
        );
    }

    #[test]
    fn prefixed_name_tests() {
        assert_eq!(
            parse("p:a").unwrap(),
            ctx(vec![step(
                Axis::Child,
                NodeTest::Name(NameTest::Named {
                    prefix: Some("p".to_string()),
                    local: "a".to_string(),
                }),
                vec![]
            )])
        );
        assert_eq!(
            parse("p:*").unwrap(),
            ctx(vec![step(
                Axis::Child,
                NodeTest::Name(NameTest::PrefixedAll {
                    prefix: "p".to_string()
                }),
                vec![]
            )])
        );
    }

    // ---- predicates --------------------------------------------------------
    #[test]
    fn numeric_predicate() {
        assert_eq!(
            parse("a[1]").unwrap(),
            ctx(vec![step(Axis::Child, named("a"), vec![Expr::Number(1.0)])])
        );
    }

    #[test]
    fn multiple_predicates() {
        assert_eq!(
            parse("a[1][2]").unwrap(),
            ctx(vec![step(
                Axis::Child,
                named("a"),
                vec![Expr::Number(1.0), Expr::Number(2.0)]
            )])
        );
    }

    #[test]
    fn path_predicate() {
        // a[b] filters by the child path b
        assert_eq!(
            parse("a[b]").unwrap(),
            ctx(vec![step(
                Axis::Child,
                named("a"),
                vec![ctx(vec![child("b")])]
            )])
        );
    }

    #[test]
    fn function_predicate() {
        // a[position()=last()]
        let expected = ctx(vec![step(
            Axis::Child,
            named("a"),
            vec![Expr::Equal {
                lhs: Box::new(Expr::Function {
                    name: q(None, "position"),
                    args: vec![],
                }),
                rhs: Box::new(Expr::Function {
                    name: q(None, "last"),
                    args: vec![],
                }),
                eq: true,
            }],
        )]);
        assert_eq!(parse("a[position()=last()]").unwrap(), expected);
    }

    #[test]
    fn dot_predicate() {
        // a[.] — the predicate is the context node, compiled as the basis op alone
        // ('.' pushes no step, so the predicate's compiled form is
        // XPATH_OP_NODE and `xmlXPathCompOpEvalToBoolean` falls through to
        // `xmlXPathCompOpEval` on it, :13578-13584).
        assert_eq!(
            parse("a[.]").unwrap(),
            ctx(vec![step(Axis::Child, named("a"), vec![ctx(vec![])])])
        );
    }

    // ---- arithmetic and boolean operators ---------------------------------
    #[test]
    fn additive_operators() {
        assert_eq!(
            parse("1 + 2").unwrap(),
            Expr::Additive {
                lhs: Box::new(Expr::Number(1.0)),
                rhs: Box::new(Expr::Number(2.0)),
                plus: true,
            }
        );
        assert_eq!(
            parse("1 - 2").unwrap(),
            Expr::Additive {
                lhs: Box::new(Expr::Number(1.0)),
                rhs: Box::new(Expr::Number(2.0)),
                plus: false,
            }
        );
    }

    #[test]
    fn multiplicative_operators() {
        assert_eq!(
            parse("2 * 3").unwrap(),
            Expr::Multiplicative {
                lhs: Box::new(Expr::Number(2.0)),
                rhs: Box::new(Expr::Number(3.0)),
                op: MulOp::Star,
            }
        );
        assert_eq!(
            parse("6 div 3").unwrap(),
            Expr::Multiplicative {
                lhs: Box::new(Expr::Number(6.0)),
                rhs: Box::new(Expr::Number(3.0)),
                op: MulOp::Div,
            }
        );
        assert_eq!(
            parse("7 mod 2").unwrap(),
            Expr::Multiplicative {
                lhs: Box::new(Expr::Number(7.0)),
                rhs: Box::new(Expr::Number(2.0)),
                op: MulOp::Mod,
            }
        );
    }

    #[test]
    fn unary_minus_parity() {
        // -1 flips sign; --1 is a number cast (parity even → negate=false)
        assert_eq!(
            parse("-1").unwrap(),
            Expr::Unary {
                expr: Box::new(Expr::Number(1.0)),
                negate: true,
            }
        );
        assert_eq!(
            parse("--1").unwrap(),
            Expr::Unary {
                expr: Box::new(Expr::Number(1.0)),
                negate: false,
            }
        );
        assert_eq!(
            parse("---1").unwrap(),
            Expr::Unary {
                expr: Box::new(Expr::Number(1.0)),
                negate: true,
            }
        );
    }

    #[test]
    fn comparison_operators() {
        assert_eq!(
            parse("a = b").unwrap(),
            Expr::Equal {
                lhs: Box::new(ctx(vec![child("a")])),
                rhs: Box::new(ctx(vec![child("b")])),
                eq: true,
            }
        );
        assert_eq!(
            parse("a != b").unwrap(),
            Expr::Equal {
                lhs: Box::new(ctx(vec![child("a")])),
                rhs: Box::new(ctx(vec![child("b")])),
                eq: false,
            }
        );
        assert_eq!(
            parse("a < b").unwrap(),
            Expr::Relational {
                lhs: Box::new(ctx(vec![child("a")])),
                rhs: Box::new(ctx(vec![child("b")])),
                op: RelOp::Lt,
            }
        );
        assert_eq!(
            parse("a <= b").unwrap(),
            Expr::Relational {
                lhs: Box::new(ctx(vec![child("a")])),
                rhs: Box::new(ctx(vec![child("b")])),
                op: RelOp::Le,
            }
        );
        assert_eq!(
            parse("a > b").unwrap(),
            Expr::Relational {
                lhs: Box::new(ctx(vec![child("a")])),
                rhs: Box::new(ctx(vec![child("b")])),
                op: RelOp::Gt,
            }
        );
        assert_eq!(
            parse("a >= b").unwrap(),
            Expr::Relational {
                lhs: Box::new(ctx(vec![child("a")])),
                rhs: Box::new(ctx(vec![child("b")])),
                op: RelOp::Ge,
            }
        );
    }

    #[test]
    fn boolean_operators() {
        assert_eq!(
            parse("a and b").unwrap(),
            Expr::And(
                Box::new(ctx(vec![child("a")])),
                Box::new(ctx(vec![child("b")]))
            )
        );
        assert_eq!(
            parse("a or b").unwrap(),
            Expr::Or(
                Box::new(ctx(vec![child("a")])),
                Box::new(ctx(vec![child("b")]))
            )
        );
    }

    #[test]
    fn union_operator() {
        assert_eq!(
            parse("a | b").unwrap(),
            Expr::Union(
                Box::new(ctx(vec![child("a")])),
                Box::new(ctx(vec![child("b")]))
            )
        );
        // three-way union is left-associative: (a|b)|c
        assert_eq!(
            parse("a | b | c").unwrap(),
            Expr::Union(
                Box::new(Expr::Union(
                    Box::new(ctx(vec![child("a")])),
                    Box::new(ctx(vec![child("b")]))
                )),
                Box::new(ctx(vec![child("c")]))
            )
        );
    }

    // ---- precedence --------------------------------------------------------
    #[test]
    fn multiplicative_binds_tighter_than_additive() {
        // 1 + 2 * 3 == 1 + (2*3)
        assert_eq!(
            parse("1 + 2 * 3").unwrap(),
            Expr::Additive {
                lhs: Box::new(Expr::Number(1.0)),
                rhs: Box::new(Expr::Multiplicative {
                    lhs: Box::new(Expr::Number(2.0)),
                    rhs: Box::new(Expr::Number(3.0)),
                    op: MulOp::Star,
                }),
                plus: true,
            }
        );
    }

    #[test]
    fn and_binds_tighter_than_or() {
        // a or b and c == a or (b and c)
        assert_eq!(
            parse("a or b and c").unwrap(),
            Expr::Or(
                Box::new(ctx(vec![child("a")])),
                Box::new(Expr::And(
                    Box::new(ctx(vec![child("b")])),
                    Box::new(ctx(vec![child("c")]))
                ))
            )
        );
    }

    #[test]
    fn unary_minus_binds_tighter_than_multiplicative() {
        // -a * b == (-a) * b   (unary is inside MultiplicativeExpr's operand)
        assert_eq!(
            parse("-a * b").unwrap(),
            Expr::Multiplicative {
                lhs: Box::new(Expr::Unary {
                    expr: Box::new(ctx(vec![child("a")])),
                    negate: true,
                }),
                rhs: Box::new(ctx(vec![child("b")])),
                op: MulOp::Star,
            }
        );
    }

    #[test]
    fn equality_binds_tighter_than_relational_via_parens() {
        // libxml2 allows (a = b) < c ; the relational layer wraps the equality
        assert!(parse("(a = b) < c").is_ok());
    }

    // ---- primaries: variables, literals, functions, parens ----------------
    #[test]
    fn variable_references() {
        assert_eq!(parse("$x").unwrap(), Expr::Variable(q(None, "x")));
        assert_eq!(parse("$p:x").unwrap(), Expr::Variable(q(Some("p"), "x")));
    }

    #[test]
    fn literals() {
        assert_eq!(parse("'x'").unwrap(), Expr::Literal("x".to_string()));
        assert_eq!(parse("\"x\"").unwrap(), Expr::Literal("x".to_string()));
        assert_eq!(parse("''").unwrap(), Expr::Literal(String::new()));
        assert_eq!(parse("42").unwrap(), Expr::Number(42.0));
        assert_eq!(parse("1.5").unwrap(), Expr::Number(1.5));
    }

    #[test]
    fn function_calls() {
        assert_eq!(
            parse("foo()").unwrap(),
            Expr::Function {
                name: q(None, "foo"),
                args: vec![],
            }
        );
        assert_eq!(
            parse("foo(1, 2)").unwrap(),
            Expr::Function {
                name: q(None, "foo"),
                args: vec![Expr::Number(1.0), Expr::Number(2.0)],
            }
        );
        assert_eq!(
            parse("p:foo()").unwrap(),
            Expr::Function {
                name: q(Some("p"), "foo"),
                args: vec![],
            }
        );
        // nested: count(//a)
        assert_eq!(
            parse("count(//a)").unwrap(),
            Expr::Function {
                name: q(None, "count"),
                args: vec![root(vec![desc_self(), child("a")])],
            }
        );
    }

    #[test]
    fn function_call_leniency_matches_libxml2() {
        // libxml2's arg loop is bounded by `while (CUR != 0)` and its trailing NEXT
        // does not require ')': `foo(` compiles as foo() (0 args), and `foo(1,`
        // (EOF after a comma) compiles as foo(1). But `foo(1` and `foo(1,)` error.
        assert_eq!(
            parse("foo(").unwrap(),
            Expr::Function {
                name: q(None, "foo"),
                args: vec![],
            }
        );
        assert_eq!(
            parse("foo(1,").unwrap(),
            Expr::Function {
                name: q(None, "foo"),
                args: vec![Expr::Number(1.0)],
            }
        );
        err("foo(1");
        err("foo(1,)");
        err("foo(,1)");
    }

    #[test]
    fn parenthesised_expressions() {
        // (a) keeps a Grouped wrapper — libxml2 compiles the group
        // through its own `xmlXPathCompileExpr(ctxt, 1)` (:10414-10417), which
        // pushes a nested SORT, so the marker is not droppable information.
        assert_eq!(
            parse("(a)").unwrap(),
            Expr::Grouped(Box::new(ctx(vec![child("a")])))
        );
        // ((a)) nests: each '(' is its own CompileExpr, so two SORT wrappers
        assert_eq!(
            parse("((a))").unwrap(),
            Expr::Grouped(Box::new(Expr::Grouped(Box::new(ctx(vec![child("a")])))))
        );
        // (1+2)*3 == Mult(Grouped(Add(1,2)), 3)
        assert_eq!(
            parse("(1+2)*3").unwrap(),
            Expr::Multiplicative {
                lhs: Box::new(Expr::Grouped(Box::new(Expr::Additive {
                    lhs: Box::new(Expr::Number(1.0)),
                    rhs: Box::new(Expr::Number(2.0)),
                    plus: true,
                }))),
                rhs: Box::new(Expr::Number(3.0)),
                op: MulOp::Star,
            }
        );
    }

    #[test]
    fn filter_expressions() {
        // (a|b)[1] — filter a union
        let union = Expr::Union(
            Box::new(ctx(vec![child("a")])),
            Box::new(ctx(vec![child("b")])),
        );
        // the group keeps its wrapper
        assert_eq!(
            parse("(a|b)[1]").unwrap(),
            Expr::Filter {
                target: Box::new(Expr::Grouped(Box::new(union))),
                predicates: vec![Expr::Number(1.0)],
            }
        );
    }

    #[test]
    fn filter_expr_followed_by_path() {
        // (a)/b — the parenthesised path is the basis (no Filter node: no
        // predicate); the group keeps its wrapper
        assert_eq!(
            parse("(a)/b").unwrap(),
            Expr::Path(Path {
                basis: Basis::Expr(Box::new(Expr::Grouped(Box::new(ctx(vec![child("a")])))),),
                steps: vec![child("b")],
            })
        );
        // (a)//b — '//' inserts descendant-or-self::node()
        assert_eq!(
            parse("(a)//b").unwrap(),
            Expr::Path(Path {
                basis: Basis::Expr(Box::new(Expr::Grouped(Box::new(ctx(vec![child("a")])))),),
                steps: vec![desc_self(), child("b")],
            })
        );
        // a predicate makes it a real FilterExpr basis: (a)[1]/b
        assert_eq!(
            parse("(a)[1]/b").unwrap(),
            Expr::Path(Path {
                basis: Basis::Expr(Box::new(Expr::Filter {
                    target: Box::new(Expr::Grouped(Box::new(ctx(vec![child("a")])))),
                    predicates: vec![Expr::Number(1.0)],
                })),
                steps: vec![child("b")],
            })
        );
    }

    // ---- corpus-realistic expressions -------------------------------------
    #[test]
    fn realistic_expressions() {
        // REC-style: descendant-or-self::node()/child::para
        assert_eq!(
            parse("descendant-or-self::node()/child::para").unwrap(),
            ctx(vec![
                step(
                    Axis::DescendantOrSelf,
                    NodeTest::Type(NodeType::Node),
                    vec![]
                ),
                child("para"),
            ])
        );
        // a predicate combining a function and a literal
        assert!(parse("//title[.='hello']").is_ok());
        // attribute with a namespace prefix
        assert!(parse("@*[starts-with(name(), 'x')]").is_ok());
    }

    // ---- error / reject cases (accept/reject must match libxml2) -----------
    #[test]
    fn rejects_empty_and_whitespace() {
        err("");
        err("   ");
    }

    #[test]
    fn rejects_trailing_tokens() {
        err("a b"); // two adjacent paths
        err("a /"); // dangling slash with no step  (libxml2: '/' then nothing)
        err("..[1]"); // abbreviated step takes no predicate → '[' is trailing
        err(".[1]");
    }

    #[test]
    fn rejects_missing_operands() {
        err("1 +");
        err("+1"); // no unary plus in XPath
        err("*1");
        err("a and");
        err("a or");
        err("1 *");
        // note: bare '/' IS valid — it selects the document root node.
    }

    #[test]
    fn rejects_unclosed_groups() {
        err("(a");
        err("(a +");
        // note: bare "foo(" is ACCEPTED by libxml2 (see function_call_leniency);
        // "foo(1" (an argument with no ',' or ')') is rejected.
        err("foo(1");
        err("a[1");
        err("a[");
    }

    #[test]
    fn the_first_error_is_reported_when_variables_are_forbidden() {
        let check = |text: &str| {
            forbid_variables(text, parse_located(text))
                .map(|_| ())
                .map_err(|e| (e.kind, e.pos))
        };
        assert_eq!(check("a[@b = 1]"), Ok(()));
        assert_eq!(check("'$x'"), Ok(()));
        assert_eq!(check("$x"), Err((ParseError::ForbiddenVariable, 2)));
        assert_eq!(
            check("//a[$x  = 1]"),
            Err((ParseError::ForbiddenVariable, 8))
        );
        assert_eq!(check("$x + ]"), Err((ParseError::ForbiddenVariable, 3)));
        assert_eq!(check("1 + ] $x"), Err((ParseError::Expr, 4)));
    }

    #[test]
    fn a_function_in_place_of_a_node_test_fails_behind_the_parenthesis() {
        let at = |text: &str| parse_located(text).unwrap_err().pos;
        assert_eq!(at("//key('a')"), 6);
        assert_eq!(at("a/ foo ( 'a')"), 8);
        assert_eq!(at("a/p:foo( 'x')"), 7);
    }

    #[test]
    fn rejects_bad_node_tests() {
        err("child::"); // no node test after ::
        err("child::1"); // number is not a node test
        err("@"); // no attribute name
        err("a::"); // 'a' is not an axis → trailing '::'
    }

    #[test]
    fn rejects_stray_punctuation() {
        err("]");
        err("[");
        err("a]");
        err(")");
    }

    #[test]
    fn specific_error_variants() {
        assert_eq!(parse("a[1").unwrap_err(), ParseError::InvalidPredicate);
        assert_eq!(parse("a b").unwrap_err(), ParseError::Trailing);
        assert_eq!(parse("1 +").unwrap_err(), ParseError::Expr);
        assert!(matches!(
            parse("'unterminated").unwrap_err(),
            ParseError::Lex(_)
        ));
    }

    // ---- Compile-time recursion limit ------------------------------

    /// `concat('a', concat('a', .. concat('a','a') ..))` with `levels` nestings.
    fn nested_concat(levels: usize) -> String {
        let mut expr = String::from("'a'");
        for _ in 0..levels {
            expr = format!("concat('a',{expr})");
        }
        expr
    }

    #[test]
    fn nested_select_at_the_compile_limit_is_rejected() {
        // `xmlXPathCompileExpr` charges `depth += 10` per nesting level (2.11.9 xpath.c:10935) and
        // rejects at `XPATH_MAX_RECURSION_DEPTH` (:10929-10930), so a select nested `MAX/10` levels
        // deep is a parse error. The oracle agrees: nest99 passes and nest100 fails on the
        // 1000-limit Windows build (10·100 = 1000). libxslt's `xsltValueOfComp` then reports "could
        // not compile select expression" and `style->errors++` fails the stylesheet load
        // (preproc.c:1248-1254). The real recursion is ~12 Rust frames per level, so on the
        // 5000-limit branch (500 levels) libtest's 2 MiB threads would overflow — run on a big
        // stack.
        let work = |levels: usize| -> Result<Expr, ParseError> { parse(&nested_concat(levels)) };
        let limit = MAX_RECURSION_DEPTH / 10;
        let handle = std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || (work(limit), work(limit - 1)))
            .expect("spawn the deep parse");
        let (at, below) = handle.join().expect("the deep parse must not panic");
        assert_eq!(
            at,
            Err(ParseError::RecursionLimit),
            "{limit} nested levels must trip the compile limit"
        );
        assert!(
            below.is_ok(),
            "{} nested levels must still parse",
            limit - 1
        );
    }

    #[test]
    fn paren_groups_count_toward_the_compile_depth() {
        // The `'(' Expr ')'` site (2.11.9 xpath.c:10417) charges the depth too, so
        // nested parentheses trip the same limit as nested calls. n parens reach
        // `MAX/10` parse_expr levels' worth of depth; below it they parse.
        let work = |parens: usize| -> Result<Expr, ParseError> {
            let mut expr = String::from("a");
            for _ in 0..parens {
                expr = format!("({expr})");
            }
            parse(&expr)
        };
        let limit = MAX_RECURSION_DEPTH / 10;
        let handle = std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || (work(limit), work(limit - 1)))
            .expect("spawn the deep parse");
        let (at, below) = handle.join().expect("the deep parse must not panic");
        assert_eq!(
            at,
            Err(ParseError::RecursionLimit),
            "{limit} paren levels must trip the compile limit"
        );
        assert!(below.is_ok(), "{} paren levels must still parse", limit - 1);
    }

    #[test]
    fn shallow_nesting_is_not_rejected() {
        // Regression guard: ordinary nesting (far below the limit) must parse, and
        // a FLAT call's arguments are siblings — they charge and refund, so a wide
        // but shallow call never accumulates compile depth (that is the EVAL chain, not this counter).
        assert!(parse(&nested_concat(20)).is_ok());
        assert!(parse("concat('a','b','c','d','e')").is_ok());
        // `//` and predicates stay shallow too.
        assert!(parse("//a[b]//c").is_ok());
    }

    /// The byte offset libxml2 2.11.9 raises at, for every probed — the judge's caret column (REAL
    /// xsltproc) confirmed each one.
    #[test]
    fn located_error_positions_match_the_judge_caret_columns() {
        fn pos(input: &str) -> usize {
            match parse_located(input) {
                Ok(_) => panic!("{input:?} must not parse"),
                Err(le) => le.pos,
            }
        }
        // exhausted → input.len() (no caret: `int1 < strlen` is false)
        assert_eq!(pos("1+"), 2);
        assert_eq!(pos("(1"), 2);
        assert_eq!(pos(""), 0);
        assert_eq!(pos("@"), 1);
        assert_eq!(pos("//"), 2);
        assert_eq!(pos("1 + "), 4);
        assert_eq!(pos("a/b/c["), 6);
        assert_eq!(pos("foo(bar"), 7);
        assert_eq!(pos("5 div "), 6);
        assert_eq!(pos("a[1"), 3);
        assert_eq!(pos("a[*"), 3);
        // offending-token start
        assert_eq!(pos("a b"), 2);
        assert_eq!(pos("()"), 1);
        assert_eq!(pos("a)"), 1);
        assert_eq!(pos("+"), 0);
        assert_eq!(pos("1,2"), 1);
        assert_eq!(pos("1 @ 2"), 2);
        assert_eq!(pos("1 eq "), 2);
        assert_eq!(pos("a | |"), 4);
        assert_eq!(pos("a ||"), 3);
        assert_eq!(pos("@ |"), 2);
        assert_eq!(pos("// |"), 3);
        assert_eq!(pos("(a |)"), 4);
        // lexer failures at the offending character
        assert_eq!(pos("'abc"), 4);
        assert_eq!(pos("$"), 1);
        assert_eq!(pos("text(1)"), 5);
        assert_eq!(pos("comment(text"), 8);
        assert_eq!(pos("processing-instruction(1)"), 23);
        assert_eq!(pos("a[text(]"), 7);
        // `a::` — the lexer's prefix-split consumes one ':' then ParseNCName
        // fails at the SECOND ':' (xpath.c CompNodeTest), not at end-of-input.
        assert_eq!(pos("a::"), 2);
    }

    /// The full stderr block libxml2 2.11.9 prints for a failed compile, per probed: the message
    /// line, then — when the raise offset is < 100 and < strlen — the expression line and the caret
    /// line (error.c:430-442).
    #[test]
    fn error_block_messages_match_the_libxml2_table() {
        fn block(input: &str) -> Vec<String> {
            let le = parse_located(input).unwrap_err();
            libxml_error_block(input, &le)
        }
        // no caret: offset == len
        assert_eq!(block("1+"), vec!["XPath error : Invalid expression"]);
        assert_eq!(block("'abc"), vec!["XPath error : Unfinished literal"]);
        assert_eq!(
            block("$"),
            vec!["XPath error : Expected $ for variable reference"]
        );
        assert_eq!(block("a[1"), vec!["XPath error : Invalid predicate"]);
        // caret at the offending token
        assert_eq!(
            block("a b"),
            vec!["XPath error : Invalid expression", "a b", "  ^"]
        );
        assert_eq!(
            block("()"),
            vec!["XPath error : Invalid expression", "()", " ^"]
        );
        assert_eq!(
            block("+"),
            vec!["XPath error : Invalid expression", "+", "^"]
        );
        assert_eq!(
            block("text(1)"),
            vec![
                "XPath error : Missing closing curly brace",
                "text(1)",
                "     ^"
            ]
        );
        assert_eq!(
            block("a::"),
            vec!["XPath error : Invalid expression", "a::", "  ^"]
        );
        assert_eq!(
            block("comment(text"),
            vec![
                "XPath error : Missing closing curly brace",
                "comment(text",
                "        ^"
            ]
        );
        assert_eq!(
            block("processing-instruction(1)"),
            vec![
                "XPath error : Start of literal".to_string(),
                "processing-instruction(1)".to_string(),
                format!("{}^", " ".repeat(23)),
            ]
        );
    }

    /// [`error_text`] is the block's MESSAGE half and nothing
    /// else: a caller that renders the block itself (the XPointer compile site)
    /// must get the same text [`libxml_error_block`] would put on its first
    /// line, for every variant the table names.
    #[test]
    fn error_text_is_the_message_half_of_the_block() {
        for input in [
            "1+",
            "$",
            "()",
            "a[1",
            "a b",
            "+",
            "text(1)",
            "a::",
            "comment(text",
            "processing-instruction(1)",
        ] {
            let le = parse_located(input).unwrap_err();
            let block = libxml_error_block(input, &le);
            assert_eq!(
                format!("XPath error : {}", error_text(&le)),
                block[0],
                "for {input:?}"
            );
        }
    }

    #[test]
    fn a_broken_token_counts_only_where_it_is_read() {
        let error = |text: &str| {
            let e = parse_located(text).unwrap_err();
            (error_text(&e), e.pos)
        };
        assert_eq!(error("$x'abc"), ("Invalid expression", 2));
        assert_eq!(error("concat('a', 'b)").0, "Unfinished literal");
        assert_eq!(error("a[1 'b"), ("Invalid predicate", 4));
        assert_eq!(error("a[ /&["), ("Invalid predicate", 4));
        assert_eq!(error("1 $"), ("Invalid expression", 2));
        assert_eq!(error("1 + $").0, "Expected $ for variable reference");
    }

    #[test]
    fn names_behind_an_at_sign_or_an_axis() {
        let pos = |text: &str| parse_located(text).unwrap_err().pos;
        assert_eq!(pos("@a :b"), 3);
        assert_eq!(pos("self::child::a"), 12);
        assert_eq!(pos("child::b:9()"), 9);
        assert_eq!(parse("a :b"), parse("a:b"));
    }

    #[test]
    fn a_step_can_begin_with_a_point_before_a_digit() {
        assert_eq!(parse_located("a/.1").unwrap_err().pos, 3);
        assert!(parse("a + .1").is_ok());
    }

    #[test]
    fn a_path_behind_an_expression_can_begin_with_two_slashes_twice() {
        assert_ne!(parse("$x// //b").unwrap(), parse("$x//b").unwrap());
        assert!(parse("a// //b").is_err());
    }

    #[test]
    fn a_slash_before_a_name_with_another_letter() {
        assert_eq!(parse_located("/\u{e9} = 1").unwrap_err().pos, 1);
        assert!(parse_simple_path("/\u{e9}").is_ok());
        assert!(parse("//\u{e9} = 1").is_ok());
    }

    /// Tokens move out of the list as they are read, and an error behind them still has its place.
    #[test]
    fn an_error_behind_a_name_keeps_its_place() {
        for (text, at) in [
            ("concat($a, 'b'", 14),
            ("concat($a 'b')", 10),
            ("a/b[c", 5),
            ("@x)", 2),
            ("f(1) g", 5),
        ] {
            let Err(error) = parse_located(text) else {
                panic!("{text} was accepted")
            };
            assert_eq!(error.pos, at, "{text}");
        }
    }
}
