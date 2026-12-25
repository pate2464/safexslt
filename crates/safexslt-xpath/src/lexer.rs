//! XPath 1.0 lexer.
//!
//! A faithful port of the lexical analysis embedded in libxml2 **2.11.9**'s hand-written XPath
//! parser (xpath.c).
//!
//! libxml2 has NO separate token stream: [`xmlXPathCompileExpr`] and its
//! siblings scan the input directly. This module produces the token stream for the parser,
//! resolving every lexical ambiguity libxml2 resolves
//! with lookahead + the preceding token:
//!
//! * `*` — MultiplyOperator vs NameTest, per the spec's disambiguation rule 1
//!   (XPath 1.0 §3.7): a preceding token that is not `@` `::` `(` `[` `,` or an
//!   Operator makes `*` a MultiplyOperator ([`rule1_context`]).
//! * Operator names `and`/`or`/`div`/`mod` — recognised by RAW PREFIX MATCH with
//!   NO word-boundary check, only in rule-1 context (libxml2 2.11.9
//!   [`xmlXPathCompAndExpr`] :10903 checks `a n d`, [`xmlXPathCompileExpr`]
//!   :10941 checks `o r`, [`xmlXPathCompMultiplicativeExpr`] :10754 checks
//!   `d i v` / `m o d`). So `1 andy` lexes as `1 AND y` — a libxml2 quirk the
//!   spec would reject (longest-token). libxslt wins.
//! * NodeType vs FunctionName — a name followed (after blanks) by `(` is a
//!   NodeType iff it is one of comment/text/node/processing-instruction
//!   ([`xmlXPathIsNodeType`] :10304, [`xmlXPathCompPathExpr`] :10595); otherwise
//!   a FunctionName. The name scan here uses ScanName semantics (': ' is a name
//!   char) so `p:text()` is a Function, not a prefixed node test.
//! * AxisName vs element name — a name is an Axis only when it is one of the 13
//!   axis names AND is followed (after blanks) by `::` ([`xmlXPathCompStep`]
//!   :11312-11322, [`xmlXPathIsAxisName`] :11173); `self` alone is the element
//!   name `self`. Blanks are allowed before `::` for axis names but NOT between
//!   a prefix and `:` for a prefixed NameTest ([`xmlXPathCompNodeTest`] :11114)
//!   — except an axis name's blanks are already consumed by CompStep, so
//!   `self :x` IS the prefixed name test `self:x`.
//! * Numbers — [`xmlXPathCompNumber`] :10059 ported exactly: digit-by-digit
//!   f64 accumulation, fraction capped at MAX_FRAC=20 (:9938) then extra digits
//!   skipped, exponent capped at 1000000, `pow(10, exp)` scaling. Quirks: `1e`
//!   and `1e+` are 1.0 (no error); `.` alone is NUMBER_ERROR; `5.` is 5.0.
//! * Literals — [`xmlXPathCompLiteral`] :10203 / [`xmlXPathParseLiteral`]
//!   :10159: bytes passing IS_CHAR_CH (tab/LF/CR or >= 0x20, chvalid.h:108) up
//!   to the closing quote; unterminated → UNFINISHED_LITERAL.
//!
//! Character classes: [`crate::chvalid`] ports libxml2's chvalid.h name
//! classes (IS_LETTER/IS_DIGIT/IS_COMBINING/IS_EXTENDER — the XML 1.0
//! character ranges, NOT Unicode properties) exactly, ASCII and non-ASCII
//! alike (corpus: general/bug-155 `select="Ältestenrat"`,
//! REC/test-12.4-1 `namespace::äöü`, general/bug-142's 日本 prefix).
//!
//! Accept/reject invariant: the lexer errors eagerly only where libxml2 also
//! rejects (lone `:`, lone `!`, unterminated literal, bad number, missing
//! name). Structural errors (adjacent operands, missing operands, trailing
//! tokens) belong to the parser, which reproduces libxml2's
//! `EvalExpr` trailing check and grammar positions.

use crate::mode::fixed;
use std::fmt;

/// An XML qualified name — libxml2 [`xmlXPathParseQName`] (2.11.9 xpath.c:9801):
/// the local part plus an optional prefix split at an IMMEDIATE `:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QName {
    pub prefix: Option<String>,
    pub local: String,
}

/// The 13 axis names ([`xmlXPathIsAxisName`], 2.11.9 xpath.c:11173).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Ancestor,
    AncestorOrSelf,
    Attribute,
    Child,
    Descendant,
    DescendantOrSelf,
    Following,
    FollowingSibling,
    Namespace,
    Parent,
    Preceding,
    PrecedingSibling,
    SelfAxis,
}

/// A NodeType node test ([`xmlXPathIsNodeType`] :10304, [`xmlXPathCompNodeTest`]
/// :11036). `Pi` carries the optional literal of `processing-instruction('x')`;
/// `Pi(None)` is `processing-instruction()` (matches any PI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeType {
    Comment,
    Text,
    Node,
    Pi(Option<String>),
}

/// A NameTest ([37] `*` | `NCName ':' '*'` | QName).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameTest {
    /// `*`
    All,
    /// a QName or bare NCName element/attribute name
    Named {
        prefix: Option<String>,
        local: String,
    },
    /// `prefix:*`
    PrefixedAll { prefix: String },
}

/// One XPath token. `Star` is the MultiplyOperator; a `*` used as a node test is
/// [`Token::NameTest`] with [`NameTest::All`].
#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    // Punctuation
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    ColonColon,
    Dot,
    DotDot,
    Slash,
    SlashSlash,
    Pipe,
    At,
    // Operators
    Plus,
    Minus,
    Star,
    Eq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Mod,
    Div,
    // Values
    Number(f64),
    Str(String),
    Var(QName),
    // Names / tests
    Axis(Axis),
    NameTest(NameTest),
    NodeType(NodeType),
    Function(QName),
}

/// Lexical error. libxml2 only distinguishes accept/reject, so these are
/// diagnostic; the variant names mirror the XPATH_* error codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LexError {
    /// XPATH_EXPR_ERROR — lone `:`, lone `!`, unexpected char, `name(` in a
    /// node-test position, a missing name where one is required, name too long.
    ExprError,
    /// XPATH_NUMBER_ERROR — `.` with no digits.
    NumberError,
    /// XPATH_UNFINISHED_LITERAL_ERROR — unterminated quote / control char inside.
    UnfinishedLiteral,
    /// XPATH_START_LITERAL_ERROR — `processing-instruction(1)` (no quote).
    StartLiteral,
    /// XPATH_VARIABLE_REF_ERROR — `$` not followed by a QName.
    VarRefError,
    /// XPATH_UNCLOSED_ERROR — `comment(text)` etc.: non-`)` after `(`.
    UnclosedNodeType,
    /// Name longer than XML_MAX_NAME_LENGTH (50000, parserInternals.h:65) on the
    /// complex-name path.
    NameTooLong,
}

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let m = match self {
            LexError::ExprError => "expression error",
            LexError::NumberError => "number error",
            LexError::UnfinishedLiteral => "unterminated literal",
            LexError::StartLiteral => "literal expected",
            LexError::VarRefError => "variable reference error",
            LexError::UnclosedNodeType => "unclosed node type",
            LexError::NameTooLong => "name too long",
        };
        f.write_str(m)
    }
}

impl std::error::Error for LexError {}

/// XML_MAX_NAME_LENGTH (parserInternals.h:65).
const MAX_NAME_LENGTH: usize = 50_000;
/// libxml2 MAX_FRAC (2.11.9 xpath.c:9938): fraction digits beyond this are
/// consumed but not accumulated.
const MAX_FRAC: usize = 20;
/// The exponent accumulation cap (2.11.9 xpath.c:10130).
const MAX_EXPONENT: i64 = 1_000_000;

/// IS_BLANK_CH (chvalid.h:90): space, tab, LF, CR. Also libxslt's IS_BLANK.
fn is_blank(c: char) -> bool {
    c == ' ' || ('\t'..='\n').contains(&c) || c == '\r'
}

/// IS_CHAR_CH (chvalid.h:108): tab, LF, CR, or >= 0x20. For valid UTF-8 this is
/// equivalent per-character to libxml2's per-byte check (every multi-byte
/// sequence of a char >= U+0020 encodes to bytes >= 0x20).
fn is_char(c: char) -> bool {
    ('\t'..='\n').contains(&c) || c == '\r' || c >= '\u{20}'
}

/// NCName start (XML Names): libxml2's complex path requires IS_LETTER or '_'
/// (2.11.9 xpath.c:9876; IS_LETTER = IS_BASECHAR || IS_IDEOGRAPHIC). Exact
/// via [`crate::chvalid`].
pub(crate) fn is_ncname_start(c: char) -> bool {
    crate::chvalid::is_letter(c) || c == '_'
}

/// NCName continuation ([`xmlXPathParseNameComplex`] 2.11.9 xpath.c:9881-9886):
/// IS_LETTER | IS_DIGIT | '.' | '-' | '_' | IS_COMBINING | IS_EXTENDER. Exact
/// via [`crate::chvalid`].
fn is_ncname_char(c: char) -> bool {
    crate::chvalid::is_letter(c)
        || crate::chvalid::is_digit(c)
        || c == '_'
        || c == '.'
        || c == '-'
        || crate::chvalid::is_combining(c)
        || crate::chvalid::is_extender(c)
}

/// ScanName continuation char = NCName char + `:` (2.11.9 xpath.c:10496-10501).
fn is_scanname_char(c: char) -> bool {
    is_ncname_char(c) || c == ':'
}

fn is_node_type_name(name: &str) -> Option<NodeType> {
    match name {
        "comment" => Some(NodeType::Comment),
        "text" => Some(NodeType::Text),
        "node" => Some(NodeType::Node),
        "processing-instruction" => Some(NodeType::Pi(None)),
        _ => None,
    }
}

fn is_axis_name(name: &str) -> Option<Axis> {
    match name {
        "ancestor" => Some(Axis::Ancestor),
        "ancestor-or-self" => Some(Axis::AncestorOrSelf),
        "attribute" => Some(Axis::Attribute),
        "child" => Some(Axis::Child),
        "descendant" => Some(Axis::Descendant),
        "descendant-or-self" => Some(Axis::DescendantOrSelf),
        "following" => Some(Axis::Following),
        "following-sibling" => Some(Axis::FollowingSibling),
        "namespace" => Some(Axis::Namespace),
        "parent" => Some(Axis::Parent),
        "preceding" => Some(Axis::Preceding),
        "preceding-sibling" => Some(Axis::PrecedingSibling),
        "self" => Some(Axis::SelfAxis),
        _ => None,
    }
}

/// Spec disambiguation rule 1 (XPath 1.0 §3.7, line 612): with a preceding
/// token that is NOT `@` `::` `(` `[` `,` or an Operator, `*` is a
/// MultiplyOperator and an NCName is an OperatorName. libxml2 approximates this
/// structurally (its operator-level checks only fire after a complete operand).
fn rule1_context(prev: Option<&Token>) -> bool {
    match prev {
        None => false,
        Some(t) => !matches!(
            t,
            Token::At
                | Token::ColonColon
                | Token::LParen
                | Token::LBracket
                | Token::Comma
                | Token::Plus
                | Token::Minus
                | Token::Star
                | Token::Eq
                | Token::Neq
                | Token::Lt
                | Token::Le
                | Token::Gt
                | Token::Ge
                | Token::And
                | Token::Or
                | Token::Mod
                | Token::Div
                | Token::Slash
                | Token::SlashSlash
                | Token::Pipe
        ),
    }
}

/// Positions where a location step's NodeTest is expected — after `@`, `::`,
/// `/`, `//`, `.` or `..`. There a `name(` that is not a NodeType is an error
/// ([`xmlXPathCompNodeTest`] :11080-11084), matching libxml2's XPATH_EXPR_ERROR.
fn is_node_test_position(prev: Option<&Token>) -> bool {
    matches!(
        prev,
        Some(Token::At)
            | Some(Token::ColonColon)
            | Some(Token::Slash)
            | Some(Token::SlashSlash)
            | Some(Token::Dot)
            | Some(Token::DotDot)
    )
}

struct Lexer<'a> {
    input: &'a str,
    pos: usize,
    /// Byte offset of the token [`Self::next_token`] is about to emit — set
    /// right after the blank skip, so [`lex_spans`] can record each token's
    /// start (libxml2 raises its XPath error AT the offending
    /// character, and error.c anchors the caret there).
    tok_start: usize,
}

impl<'a> Lexer<'a> {
    fn char_at(&self, pos: usize) -> Option<char> {
        match self.input.as_bytes().get(pos) {
            Some(&byte) if byte.is_ascii() => Some(char::from(byte)),
            _ => self.input[pos..].chars().next(),
        }
    }

    fn starts_with(&self, kw: &str) -> bool {
        self.input[self.pos..].starts_with(kw)
    }

    fn skip_blanks(&mut self) {
        while let Some(c) = self.char_at(self.pos) {
            if is_blank(c) {
                self.pos += c.len_utf8();
            } else {
                break;
            }
        }
    }

    /// Produce the next token, or None at end of input. `prev` drives the
    /// disambiguation rules.
    fn next_token(&mut self, prev: Option<&Token>) -> Result<Option<Token>, LexError> {
        self.skip_blanks();
        self.tok_start = self.pos;
        let c = match self.char_at(self.pos) {
            None => return Ok(None),
            Some(c) => c,
        };

        // Operator-name prefix quirks — rule-1 context only, raw prefix match,
        // no word boundary (libxml2 :10903 / :10941 / :10754-10756).
        if rule1_context(prev) {
            if fixed() && self.name_goes_on_after_operator() {
                return Err(LexError::ExprError);
            }
            if self.starts_with("and") {
                self.pos += 3;
                return Ok(Some(Token::And));
            }
            if self.starts_with("or") {
                self.pos += 2;
                return Ok(Some(Token::Or));
            }
            if self.starts_with("div") {
                self.pos += 3;
                return Ok(Some(Token::Div));
            }
            if self.starts_with("mod") {
                self.pos += 3;
                return Ok(Some(Token::Mod));
            }
        }

        let tok = match c {
            '(' => {
                self.pos += 1;
                Token::LParen
            }
            ')' => {
                self.pos += 1;
                Token::RParen
            }
            '[' => {
                self.pos += 1;
                Token::LBracket
            }
            ']' => {
                self.pos += 1;
                Token::RBracket
            }
            ',' => {
                self.pos += 1;
                Token::Comma
            }
            '+' => {
                self.pos += 1;
                Token::Plus
            }
            '-' => {
                self.pos += 1;
                Token::Minus
            }
            // A single '=' — libxml2 consumes one at a time, so "==" is two Eq
            // tokens (and "1 == 2" is a parse error there).
            '=' => {
                self.pos += 1;
                Token::Eq
            }
            '!' => {
                if self.starts_with("!=") {
                    self.pos += 2;
                    Token::Neq
                } else {
                    return Err(LexError::ExprError);
                }
            }
            '<' => {
                if self.starts_with("<=") {
                    self.pos += 2;
                    Token::Le
                } else {
                    self.pos += 1;
                    Token::Lt
                }
            }
            '>' => {
                if self.starts_with(">=") {
                    self.pos += 2;
                    Token::Ge
                } else {
                    self.pos += 1;
                    Token::Gt
                }
            }
            '*' => {
                self.pos += 1;
                if rule1_context(prev) {
                    Token::Star
                } else {
                    Token::NameTest(NameTest::All)
                }
            }
            '/' => {
                if self.starts_with("//") {
                    self.pos += 2;
                    Token::SlashSlash
                } else {
                    self.pos += 1;
                    Token::Slash
                }
            }
            '|' => {
                self.pos += 1;
                Token::Pipe
            }
            '@' => {
                self.pos += 1;
                Token::At
            }
            '$' => {
                self.pos += 1;
                return self.scan_var().map(Some);
            }
            '"' | '\'' => return self.scan_literal().map(|s| Some(Token::Str(s))),
            ':' => {
                if self.starts_with("::") {
                    self.pos += 2;
                    Token::ColonColon
                } else {
                    return Err(LexError::ExprError);
                }
            }
            '.' => {
                if self.char_at(self.pos + 1) == Some('.') {
                    self.pos += 2;
                    Token::DotDot
                } else if self
                    .char_at(self.pos + 1)
                    .is_some_and(|d| d.is_ascii_digit())
                    // A step, not a number: `a/.1` is `a/.` with a 1 behind it.
                    && !matches!(prev, Some(Token::Slash | Token::SlashSlash))
                {
                    return self.scan_number().map(|n| Some(Token::Number(n)));
                } else {
                    self.pos += 1;
                    Token::Dot
                }
            }
            c if c.is_ascii_digit() => return self.scan_number().map(|n| Some(Token::Number(n))),
            c if is_ncname_start(c) => return self.scan_name(prev).map(Some),
            _ => return Err(LexError::ExprError),
        };
        Ok(Some(tok))
    }

    /// The value of the digit at a position.
    fn digit_at(&self, pos: usize) -> Option<u8> {
        let c = self.char_at(pos)?;
        c.is_ascii_digit().then(|| c as u8 - b'0')
    }

    /// Scan a Literal ([`xmlXPathCompLiteral`] :10203). The caller may pass any
    /// char; a non-quote yields START_LITERAL (for `processing-instruction(1)`).
    fn scan_literal(&mut self) -> Result<String, LexError> {
        let q = match self.char_at(self.pos) {
            Some(q @ ('"' | '\'')) => q,
            _ => return Err(LexError::StartLiteral),
        };
        self.pos += q.len_utf8();
        let start = self.pos;
        loop {
            match self.char_at(self.pos) {
                None => return Err(LexError::UnfinishedLiteral),
                Some(c) if c == q => {
                    let s = self.input[start..self.pos].to_string();
                    self.pos += c.len_utf8();
                    return Ok(s);
                }
                Some(c) if is_char(c) => self.pos += c.len_utf8(),
                Some(_) => return Err(LexError::UnfinishedLiteral),
            }
        }
    }

    /// Whether the text here is a name that only starts like an operator. The longest name counts (XPath 3.7), so `1 andy`
    /// has no operator, while libxml2 reads it as `1 and y`.
    fn name_goes_on_after_operator(&self) -> bool {
        ["and", "or", "div", "mod"].iter().any(|operator| {
            self.starts_with(operator)
                && self
                    .char_at(self.pos + operator.len())
                    .is_some_and(is_ncname_char)
        })
    }

    /// Read `Digits ('.' Digits?)? | '.' Digits` (XPath 3.7) as the nearest number. libxml2 knows exponents as well, and
    /// can be off by one in the last place.
    fn scan_number_of_the_specification(&mut self) -> Result<f64, LexError> {
        let start = self.pos;
        while self.digit_at(self.pos).is_some() {
            self.pos += 1;
        }
        if self.char_at(self.pos) == Some('.') {
            self.pos += 1;
            while self.digit_at(self.pos).is_some() {
                self.pos += 1;
            }
        }
        let number = self.input[start..self.pos].parse();
        // `1e3` or `2x`: a name can't follow without a blank, and with one it would be an operator.
        if self.char_at(self.pos).is_some_and(is_ncname_start) && !self.operator_follows() {
            return Err(LexError::ExprError);
        }
        number.map_err(|_| LexError::NumberError)
    }

    /// Whether an operator with a name stands here, as in `1div 2`.
    fn operator_follows(&self) -> bool {
        !self.name_goes_on_after_operator()
            && ["and", "or", "div", "mod"]
                .iter()
                .any(|operator| self.starts_with(operator))
    }

    /// Scan a Number, porting [`xmlXPathCompNumber`] (2.11.9 xpath.c:10059)
    /// exactly. The caller guarantees the first char is a digit or `.`.
    fn scan_number(&mut self) -> Result<f64, LexError> {
        if fixed() {
            return self.scan_number_of_the_specification();
        }
        let mut ret = 0.0f64;
        let mut ok = false;
        // Integer part: ret = ret*10 + digit (double accumulation, as in C).
        while let Some(c) = self.char_at(self.pos) {
            if c.is_ascii_digit() {
                ret = ret * 10.0 + f64::from(c as u8 - b'0');
                ok = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.char_at(self.pos) == Some('.') {
            self.pos += 1;
            let next_digit = self.char_at(self.pos).is_some_and(|d| d.is_ascii_digit());
            if !next_digit && !ok {
                return Err(LexError::NumberError);
            }
            let mut frac = 0usize;
            while self.char_at(self.pos) == Some('0') {
                frac += 1;
                self.pos += 1;
            }
            let max = frac + MAX_FRAC;
            let mut fraction = 0.0f64;
            while let Some(d) = self.digit_at(self.pos).filter(|_| frac < max) {
                fraction = fraction * 10.0 + f64::from(d);
                frac += 1;
                self.pos += 1;
            }
            fraction /= 10.0f64.powf(frac as f64);
            ret += fraction;
            // Skip any extra fraction digits beyond the cap.
            while self.char_at(self.pos).is_some_and(|d| d.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        if self.char_at(self.pos) == Some('e') || self.char_at(self.pos) == Some('E') {
            self.pos += 1;
            let mut exp_neg = false;
            if self.char_at(self.pos) == Some('-') {
                exp_neg = true;
                self.pos += 1;
            } else if self.char_at(self.pos) == Some('+') {
                self.pos += 1;
            }
            let mut exponent = 0i64;
            while let Some(d) = self.digit_at(self.pos) {
                if exponent < MAX_EXPONENT {
                    exponent = exponent * 10 + i64::from(d);
                }
                self.pos += 1;
            }
            if exp_neg {
                exponent = -exponent;
            }
            ret *= 10.0f64.powf(exponent as f64);
        }
        Ok(ret)
    }

    /// Scan a VariableReference `'$' QName` ([`xmlXPathCompVariableReference`]
    /// :10265). The caller consumed `$`. ParseQName requires an IMMEDIATE `:`.
    fn scan_var(&mut self) -> Result<Token, LexError> {
        let qname = self.parse_qname().map_err(|e| match e {
            LexError::NameTooLong => e,
            _ => LexError::VarRefError,
        })?;
        Ok(Token::Var(qname))
    }

    /// [`xmlXPathParseQName`] (2.11.9 xpath.c:9801): an NCName, then an
    /// optional `:` + NCName split (the `:` must be immediate). Ok(None) from
    /// the NCName scan is an error here.
    fn parse_qname(&mut self) -> Result<QName, LexError> {
        let nc1 = self.scan_ncname()?.ok_or(LexError::ExprError)?;
        if self.char_at(self.pos) == Some(':') {
            self.pos += 1;
            let nc2 = self.scan_ncname()?.ok_or(LexError::ExprError)?;
            return Ok(QName {
                prefix: Some(nc1),
                local: nc2,
            });
        }
        Ok(QName {
            prefix: None,
            local: nc1,
        })
    }

    /// [`xmlXPathParseNCName`] (2.11.9 xpath.c:9748) + the complex path
    /// ([`xmlXPathParseNameComplex`] :9864). Returns Ok(None) when no name char
    /// is present (libxml2 returns NULL); Err(NameTooLong) on the complex path
    /// over the limit. Sets `self.pos` to the end of the name on success.
    fn scan_ncname(&mut self) -> Result<Option<String>, LexError> {
        let start = self.pos;
        // Accelerator: first char ASCII letter or '_', then [A-Za-z0-9._-]*; if
        // the next char is one of the stop set, return WITHOUT the length check.
        if let Some(c0) = self.char_at(start) {
            if c0.is_ascii_alphabetic() || c0 == '_' {
                let mut end = start + c0.len_utf8();
                while self
                    .char_at(end)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
                {
                    end += 1;
                }
                if self
                    .char_at(end)
                    .is_some_and(|c| matches!(c, ' ' | '>' | '/' | '[' | ']' | ':' | '@' | '*'))
                {
                    self.pos = end;
                    return Ok(Some(self.input[start..end].to_string()));
                }
                // else: fall through to the complex path (length check applies).
            }
        }
        // Complex path (qualified=0): first char IS_LETTER or '_', then
        // NCName chars; names over XML_MAX_NAME_LENGTH are an error.
        let c0 = match self.char_at(start) {
            None => return Ok(None),
            Some(c) => c,
        };
        if !is_ncname_start(c0) {
            return Ok(None);
        }
        let mut end = start;
        while let Some(c) = self.char_at(end) {
            if is_ncname_char(c) {
                end += c.len_utf8();
            } else {
                break;
            }
        }
        let name = &self.input[start..end];
        if name.is_empty() {
            return Ok(None);
        }
        if name.len() > MAX_NAME_LENGTH {
            // libxml2 raises AFTER moving `cur` to the end of the name
            // (2.11.9 xpath.c:9852 accelerator / :9898 complex), so record that
            // offset — the caret block then never fires for a 50001-char name.
            self.pos = end;
            return Err(LexError::NameTooLong);
        }
        self.pos = end;
        Ok(Some(name.to_string()))
    }

    /// ScanName (non-consuming in libxml2, [`xmlXPathScanName`] :10481): NCName
    /// chars plus `:`. The caller guarantees a name start.
    fn scan_scanname_end(&self, from: usize) -> usize {
        let mut end = from;
        while let Some(c) = self.char_at(end) {
            if is_scanname_char(c) {
                end += c.len_utf8();
            } else {
                break;
            }
        }
        end
    }

    /// The big name classifier: NodeType / Function / Axis / NameTest, resolving
    /// libxml2's [`xmlXPathCompPathExpr`] lookahead (:10529), [`xmlXPathCompStep`]
    /// (:11253) and [`xmlXPathCompNodeTest`] (:11036).
    fn scan_name(&mut self, prev: Option<&Token>) -> Result<Token, LexError> {
        let start = self.pos;
        // 1. ScanName-style scan (includes ':') — the PathExpr lookahead name.
        let sname_end = self.scan_scanname_end(start);
        let sname = &self.input[start..sname_end];

        // PathExpr (:10565): if the scanned name contains "::", it is ALWAYS a
        // location path (axis) — checked BEFORE the '(' function/nodetype split.
        if sname.contains("::") {
            return self.scan_location_flow(start, prev);
        }

        // 2. Walk forward skipping blanks to the first non-blank char (:10576).
        let mut p = sname_end;
        while self.char_at(p).is_some_and(is_blank) {
            p += 1;
        }

        if self.char_at(p) == Some('(') {
            if let Some(kind) = is_node_type_name(sname) {
                // NodeType node test: consume '(' [PI literal] ')'.
                self.pos = sname_end;
                let nt = self.scan_node_type_parens(kind)?;
                return Ok(Token::NodeType(nt));
            } else if is_node_test_position(prev) {
                // With a prefix the name is a test of its own, and the '(' is what doesn't fit.
                if sname.contains(':') {
                    return self.scan_location_flow(start, prev);
                }
                // CompNodeTest :11080 — a non-NodeType name '(' in a node-test
                // position is XPATH_EXPR_ERROR, raised after the '('.
                self.pos = p + 1;
                return Err(LexError::ExprError);
            } else {
                // Function call: ParseQName split. The '(' and the argument list
                // are left as separate tokens for the parser (args are arbitrary
                // expressions), so this emits just the FunctionName token.
                self.pos = start;
                let qname = self.parse_qname()?;
                return Ok(Token::Function(qname));
            }
        }

        // 3. Location-path flow: CompStep + CompNodeTest.
        self.scan_location_flow(start, prev)
    }

    /// Location-path flow: [`xmlXPathCompStep`] (:11253) + [`xmlXPathCompNodeTest`]
    /// (:11036). Resolves Axis vs NameTest, including the prefix-split blank
    /// rules. `start` is the beginning of the name; `prev` is the preceding token.
    fn scan_location_flow(
        &mut self,
        start: usize,
        prev: Option<&Token>,
    ) -> Result<Token, LexError> {
        self.pos = start;
        let nc = self.scan_ncname()?.ok_or(LexError::ExprError)?;
        let nc_end = self.pos;
        // After `@` or `axis::` CompNodeTest reads the name itself: it can't be an axis there, and a
        // blank behind it is seen, so `@a :b` is no prefixed name (:11063, :11114).
        if matches!(prev, Some(Token::At | Token::ColonColon)) {
            return self.scan_name_test_tail(&nc, nc_end);
        }
        if let Some(axis) = is_axis_name(&nc) {
            // CompStep :11314 — SKIP_BLANKS then check "::".
            let mut q = nc_end;
            while self.char_at(q).is_some_and(is_blank) {
                q += 1;
            }
            if self.input[q..].starts_with("::") {
                // Emit Axis; the main loop scans "::" as ColonColon.
                self.pos = nc_end;
                return Ok(Token::Axis(axis));
            }
            // Not "::": axis=CHILD, and CompStep already consumed the blanks, so
            // CompNodeTest sees the char at q with its `blanks` flag false.
            return self.scan_name_test_tail(&nc, q);
        }
        // CompStep has read the name and skips the blanks behind it before it hands the name to
        // CompNodeTest, so the prefix splits across them.
        let mut q = nc_end;
        while self.char_at(q).is_some_and(is_blank) {
            q += 1;
        }
        self.scan_name_test_tail(&nc, q)
    }

    /// Finish a NameTest from `name`, checking for a prefix split at position
    /// `p` ([`xmlXPathCompNodeTest`] :11114-11147). `p` is where CompNodeTest's
    /// CUR sits (blanks already consumed for axis names).
    fn scan_name_test_tail(&mut self, name: &str, p: usize) -> Result<Token, LexError> {
        if self.char_at(p) == Some(':') {
            if self.char_at(p + 1) == Some('*') {
                self.pos = p + 2;
                return Ok(Token::NameTest(NameTest::PrefixedAll {
                    prefix: name.to_string(),
                }));
            }
            self.pos = p + 1;
            let local = self.scan_ncname()?.ok_or(LexError::ExprError)?;
            return Ok(Token::NameTest(NameTest::Named {
                prefix: Some(name.to_string()),
                local,
            }));
        }
        self.pos = p;
        Ok(Token::NameTest(NameTest::Named {
            prefix: None,
            local: name.to_string(),
        }))
    }

    /// Consume `(` [PI literal] `)` after a NodeType name
    /// ([`xmlXPathCompNodeTest`] :11067-11111). `kind` is the resolved node type;
    /// a PI may carry a literal (which must be a quote or START_LITERAL).
    fn scan_node_type_parens(&mut self, kind: NodeType) -> Result<NodeType, LexError> {
        self.skip_blanks(); // blanks before '(' are allowed (CompNodeTest SKIP_BLANKS)
        self.pos += 1; // '('
        self.skip_blanks();
        let mut lit = None;
        if matches!(kind, NodeType::Pi(_)) && self.char_at(self.pos) != Some(')') {
            lit = Some(self.scan_literal()?);
            self.skip_blanks();
        }
        if self.char_at(self.pos) != Some(')') {
            return Err(LexError::UnclosedNodeType);
        }
        self.pos += 1; // ')'
        Ok(match kind {
            NodeType::Pi(_) => NodeType::Pi(lit),
            other => other,
        })
    }
}

/// Tokenize an XPath expression into a token stream.
///
/// Returns Err on a lexical error (which libxml2 would also reject); structural
/// errors are left to the parser. Whitespace (IS_BLANK: space/tab/LF/CR) between
/// tokens is skipped.
pub fn lex(input: &str) -> Result<Vec<Token>, LexError> {
    let mut lx = Lexer {
        input,
        pos: 0,
        tok_start: 0,
    };
    let mut tokens = Vec::new();
    while let Some(tok) = lx.next_token(tokens.last())? {
        tokens.push(tok);
    }
    Ok(tokens)
}

/// A lexical failure WITH the byte offset libxml2 2.11.9 raises
/// at: `ctxt->cur` when `xmlXPathErr` fires (xpath.c:740-741 hands
/// `int1 = ctxt->cur - ctxt->base` to the error), i.e. the offending character —
/// or the end of the input when a scan ran out of characters.
pub struct LexFail {
    pub err: LexError,
    pub pos: usize,
    /// Where the broken token begins.
    pub start: usize,
    /// The tokens in front of it, and where each of them begins.
    pub tokens: Vec<Token>,
    pub starts: Vec<usize>,
}

/// Like [`lex`], but also returns each token's START offset (a parallel array)
/// and reports the failure offset. libxml2's engine raises its error AT the
/// offending character, and error.c (2.11.9:430-442) prints the expression and
/// caret lines anchored there — so the position is observable stderr.
pub fn lex_spans(input: &str) -> Result<(Vec<Token>, Vec<usize>), LexFail> {
    let mut lx = Lexer {
        input,
        pos: 0,
        tok_start: 0,
    };
    // Room for most expressions of stylesheets, so that the lists rarely grow.
    let room = (input.len() / 3 + 1).min(16);
    let mut tokens = Vec::with_capacity(room);
    let mut starts = Vec::with_capacity(room);
    loop {
        match lx.next_token(tokens.last()) {
            Ok(None) => break,
            Ok(Some(tok)) => {
                starts.push(lx.tok_start);
                tokens.push(tok);
            }
            Err(err) => {
                return Err(LexFail {
                    err,
                    pos: lx.pos,
                    start: lx.tok_start,
                    tokens,
                    starts,
                });
            }
        }
    }
    Ok((tokens, starts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(prefix: Option<&str>, local: &str) -> QName {
        QName {
            prefix: prefix.map(str::to_string),
            local: local.to_string(),
        }
    }

    #[test]
    fn basic_path_tokens() {
        assert_eq!(
            lex("a/b").unwrap(),
            vec![
                Token::NameTest(NameTest::Named {
                    prefix: None,
                    local: "a".into()
                }),
                Token::Slash,
                Token::NameTest(NameTest::Named {
                    prefix: None,
                    local: "b".into()
                }),
            ]
        );
        assert_eq!(
            lex("//a").unwrap(),
            vec![
                Token::SlashSlash,
                Token::NameTest(NameTest::Named {
                    prefix: None,
                    local: "a".into()
                }),
            ]
        );
        // attributes and abbreviations
        assert_eq!(lex("@a").unwrap()[0], Token::At);
        assert_eq!(lex("a[1]").unwrap()[1], Token::LBracket);
        assert_eq!(lex("a[.]").unwrap()[2], Token::Dot);
        assert_eq!(lex("a[..]").unwrap()[2], Token::DotDot);
        assert_eq!(lex("a[b]").unwrap()[1], Token::LBracket);
    }

    #[test]
    fn node_types() {
        assert_eq!(
            lex("text()").unwrap(),
            vec![Token::NodeType(NodeType::Text)]
        );
        assert_eq!(
            lex("comment()").unwrap(),
            vec![Token::NodeType(NodeType::Comment)]
        );
        assert_eq!(
            lex("node()").unwrap(),
            vec![Token::NodeType(NodeType::Node)]
        );
        assert_eq!(
            lex("processing-instruction()").unwrap(),
            vec![Token::NodeType(NodeType::Pi(None))]
        );
        assert_eq!(
            lex("processing-instruction('x')").unwrap(),
            vec![Token::NodeType(NodeType::Pi(Some("x".into())))]
        );
        // blanks allowed inside the parens
        assert_eq!(
            lex("text ( )").unwrap(),
            vec![Token::NodeType(NodeType::Text)]
        );
        assert_eq!(
            lex("processing-instruction( 'x' )").unwrap(),
            vec![Token::NodeType(NodeType::Pi(Some("x".into())))]
        );
    }

    #[test]
    fn node_type_errors() {
        assert_eq!(lex("text(x)").unwrap_err(), LexError::UnclosedNodeType);
        assert_eq!(lex("comment(1)").unwrap_err(), LexError::UnclosedNodeType);
        assert_eq!(
            lex("processing-instruction(1)").unwrap_err(),
            LexError::StartLiteral
        );
        assert_eq!(lex("text(").unwrap_err(), LexError::UnclosedNodeType);
    }

    #[test]
    fn functions_vs_nodetypes() {
        // a Function emits just the name token; '(' args ')' are separate tokens
        assert_eq!(
            lex("foo()").unwrap(),
            vec![
                Token::Function(q(None, "foo")),
                Token::LParen,
                Token::RParen
            ]
        );
        assert_eq!(
            lex("count(//a)").unwrap()[0],
            Token::Function(q(None, "count"))
        );
        // a prefixed name followed by '(' is a Function (ScanName includes ':')
        assert_eq!(
            lex("p:text()").unwrap(),
            vec![
                Token::Function(q(Some("p"), "text")),
                Token::LParen,
                Token::RParen,
            ]
        );
        // but a prefixed name WITHOUT '(' is a NameTest
        assert_eq!(
            lex("p:text").unwrap(),
            vec![Token::NameTest(NameTest::Named {
                prefix: Some("p".into()),
                local: "text".into(),
            })]
        );
    }

    #[test]
    fn function_in_node_test_position_is_error() {
        // after @ :: / // . .. a non-NodeType name '(' is an error
        assert_eq!(lex("@foo()").unwrap_err(), LexError::ExprError);
        assert_eq!(lex("self::foo()").unwrap_err(), LexError::ExprError);
        assert_eq!(lex("a/foo()").unwrap_err(), LexError::ExprError);
        assert_eq!(lex("//foo()").unwrap_err(), LexError::ExprError);
        assert_eq!(lex(".foo()").unwrap_err(), LexError::ExprError);
        assert_eq!(lex("..foo()").unwrap_err(), LexError::ExprError);
        // but NodeType is fine there
        assert_eq!(lex("@text()").unwrap()[1], Token::NodeType(NodeType::Text));
        assert_eq!(lex("a/text()").unwrap()[2], Token::NodeType(NodeType::Text));
    }

    #[test]
    fn axes() {
        assert_eq!(
            lex("self::node()").unwrap(),
            vec![
                Token::Axis(Axis::SelfAxis),
                Token::ColonColon,
                Token::NodeType(NodeType::Node),
            ]
        );
        // blanks allowed before "::" for an axis name
        assert_eq!(
            lex("self ::node()").unwrap()[0],
            Token::Axis(Axis::SelfAxis)
        );
        assert_eq!(
            lex("ancestor::*/a").unwrap()[0],
            Token::Axis(Axis::Ancestor)
        );
        assert_eq!(
            lex("attribute::x").unwrap()[0],
            Token::Axis(Axis::Attribute)
        );
        assert_eq!(
            lex("descendant-or-self::node()").unwrap()[0],
            Token::Axis(Axis::DescendantOrSelf)
        );
        // "self" alone is the element name, NOT an axis
        assert_eq!(
            lex("self").unwrap(),
            vec![Token::NameTest(NameTest::Named {
                prefix: None,
                local: "self".into()
            })]
        );
        assert_eq!(
            lex("self[1]").unwrap()[0],
            Token::NameTest(NameTest::Named {
                prefix: None,
                local: "self".into()
            })
        );
        assert_eq!(
            lex("self/x").unwrap()[0],
            Token::NameTest(NameTest::Named {
                prefix: None,
                local: "self".into()
            })
        );
    }

    #[test]
    fn prefixed_name_tests() {
        assert_eq!(
            lex("p:a").unwrap(),
            vec![Token::NameTest(NameTest::Named {
                prefix: Some("p".into()),
                local: "a".into(),
            })]
        );
        assert_eq!(
            lex("p:*").unwrap(),
            vec![Token::NameTest(NameTest::PrefixedAll {
                prefix: "p".into()
            })]
        );
        // an axis name not followed by "::" still prefix-splits (blanks consumed)
        assert_eq!(
            lex("self :x").unwrap(),
            vec![Token::NameTest(NameTest::Named {
                prefix: Some("self".into()),
                local: "x".into(),
            })]
        );
        assert_eq!(
            lex("self:*").unwrap(),
            vec![Token::NameTest(NameTest::PrefixedAll {
                prefix: "self".into()
            })]
        );
        // a blank before ':' is skipped by CompNodeTest's leading SKIP_BLANKS,
        // so a top-level prefixed name still splits across the blank
        assert_eq!(
            lex("p :a").unwrap(),
            vec![Token::NameTest(NameTest::Named {
                prefix: Some("p".into()),
                local: "a".into(),
            })]
        );
        // "a:b:c" → a:b then lone ':' → error
        assert_eq!(lex("a:b:c").unwrap_err(), LexError::ExprError);
    }

    #[test]
    fn star_disambiguation() {
        // rule-1 context → MultiplyOperator
        assert_eq!(lex("2 * 3").unwrap()[1], Token::Star);
        assert_eq!(lex("a * b").unwrap()[1], Token::Star);
        assert_eq!(lex("a[1] * b").unwrap()[4], Token::Star);
        assert_eq!(lex("foo() * 2").unwrap()[3], Token::Star);
        // exception list → NameTest
        assert_eq!(lex("*").unwrap(), vec![Token::NameTest(NameTest::All)]);
        assert_eq!(lex("a[*]").unwrap()[2], Token::NameTest(NameTest::All));
        assert_eq!(lex("foo()[*]").unwrap()[4], Token::NameTest(NameTest::All));
        assert_eq!(lex("@*").unwrap()[1], Token::NameTest(NameTest::All));
        assert_eq!(lex("self::*").unwrap()[2], Token::NameTest(NameTest::All));
        assert_eq!(lex("( * )").unwrap()[1], Token::NameTest(NameTest::All));
        assert_eq!(lex("a[.]*2").unwrap()[4], Token::Star); // after ']'; Dot is not an exception
        assert_eq!(lex("..*2").unwrap()[1], Token::Star);
    }

    #[test]
    fn corrected_operators_are_whole_names() {
        let _mode = crate::mode::Mode::Fixed.enter();
        for text in [
            "1 andy",
            "1 and2",
            "1 or-2",
            "10 div2",
            "4 mod.5",
            "a and\u{e9}",
        ] {
            assert_eq!(lex(text), Err(LexError::ExprError), "{text}");
        }
        assert_eq!(lex("1 and(2)").unwrap()[1], Token::And);
        assert_eq!(lex("a or'x'").unwrap()[1], Token::Or);
        assert_eq!(lex("$a div$b").unwrap().len(), 3);
        assert_eq!(lex("and and and").unwrap()[1], Token::And);
        assert_eq!(lex("a/order").unwrap().len(), 3);
    }

    #[test]
    fn corrected_numbers_have_no_exponent() {
        let _mode = crate::mode::Mode::Fixed.enter();
        for text in ["1e3", "1.5E3", "2x", "1divide 2"] {
            assert_eq!(lex(text), Err(LexError::ExprError), "{text}");
        }
        assert_eq!(lex("1div 2").unwrap()[1], Token::Div);
        assert_eq!(lex("1. + .5").unwrap()[2], Token::Number(0.5));
        assert_eq!(
            lex("0.49999999999999994").unwrap(),
            [Token::Number(0.499_999_999_999_999_94)]
        );
    }

    #[test]
    fn operator_names_rule1() {
        assert_eq!(lex("1 and 2").unwrap()[1], Token::And);
        assert_eq!(lex("1 or 2").unwrap()[1], Token::Or);
        assert_eq!(lex("1 div 2").unwrap()[1], Token::Div);
        assert_eq!(lex("1 mod 2").unwrap()[1], Token::Mod);
        // no word boundary: "andy" → AND + y  (libxml2 quirk)
        assert_eq!(
            lex("1 andy").unwrap(),
            vec![
                Token::Number(1.0),
                Token::And,
                Token::NameTest(NameTest::Named {
                    prefix: None,
                    local: "y".into()
                }),
            ]
        );
        assert_eq!(lex("1 orx").unwrap()[1], Token::Or);
        assert_eq!(lex("1 divx").unwrap()[1], Token::Div);
        assert_eq!(lex("1 modx").unwrap()[1], Token::Mod);
        assert_eq!(
            lex("1 and2").unwrap(),
            vec![Token::Number(1.0), Token::And, Token::Number(2.0)]
        );
        // "and"/"or" alone are element names (no preceding token)
        assert_eq!(
            lex("and").unwrap(),
            vec![Token::NameTest(NameTest::Named {
                prefix: None,
                local: "and".into()
            })]
        );
        assert_eq!(
            lex("or").unwrap(),
            vec![Token::NameTest(NameTest::Named {
                prefix: None,
                local: "or".into()
            })]
        );
        // exception list protects them
        assert_eq!(
            lex("@and").unwrap()[1],
            Token::NameTest(NameTest::Named {
                prefix: None,
                local: "and".into()
            })
        );
        assert_eq!(
            lex("(and)").unwrap()[1],
            Token::NameTest(NameTest::Named {
                prefix: None,
                local: "and".into()
            })
        );
        // after an Operator ("*"), "and" is a name (rule-1 exception)
        assert_eq!(
            lex("2 * and").unwrap()[2],
            Token::NameTest(NameTest::Named {
                prefix: None,
                local: "and".into()
            })
        );
    }

    #[test]
    fn numbers() {
        assert_eq!(lex("1").unwrap(), vec![Token::Number(1.0)]);
        assert_eq!(lex("1.5").unwrap(), vec![Token::Number(1.5)]);
        assert_eq!(lex(".5").unwrap(), vec![Token::Number(0.5)]);
        assert_eq!(lex("5.").unwrap(), vec![Token::Number(5.0)]);
        assert_eq!(lex("1e2").unwrap(), vec![Token::Number(100.0)]);
        assert_eq!(lex("1E2").unwrap(), vec![Token::Number(100.0)]);
        assert_eq!(lex("1e-2").unwrap(), vec![Token::Number(0.01)]);
        assert_eq!(lex("1e+2").unwrap(), vec![Token::Number(100.0)]);
        // quirks: "1e" and "1e+" are 1.0 (no error); a lone "." is the self-axis
        // Dot (libxml2 PathExpr sends '.'+digit to CompNumber, '.' alone to lc=1)
        assert_eq!(lex("1e").unwrap(), vec![Token::Number(1.0)]);
        assert_eq!(lex("1e+").unwrap(), vec![Token::Number(1.0)]);
        assert_eq!(lex(".").unwrap(), vec![Token::Dot]);
        // exponent cap → inf
        assert_eq!(
            lex("1e9999999").unwrap(),
            vec![Token::Number(f64::INFINITY)]
        );
        // MAX_FRAC: long fractions accumulate the first 20 digits then skip the
        // rest (not f64-observable, but the path must terminate and not error)
        assert!(matches!(
            lex("0.123456789012345678901234567890").unwrap()[0],
            Token::Number(_)
        ));
    }

    #[test]
    fn literals() {
        assert_eq!(lex("'x'").unwrap(), vec![Token::Str("x".into())]);
        assert_eq!(lex("\"x\"").unwrap(), vec![Token::Str("x".into())]);
        assert_eq!(lex("''").unwrap(), vec![Token::Str(String::new())]);
        assert_eq!(lex("'a\nb'").unwrap(), vec![Token::Str("a\nb".into())]);
        assert_eq!(
            lex("'unterminated").unwrap_err(),
            LexError::UnfinishedLiteral
        );
        // a control char inside the literal ends it → unfinished
        assert_eq!(
            lex("'a\u{000b}b'").unwrap_err(),
            LexError::UnfinishedLiteral
        );
    }

    #[test]
    fn variables() {
        assert_eq!(lex("$x").unwrap(), vec![Token::Var(q(None, "x"))]);
        assert_eq!(lex("$p:x").unwrap(), vec![Token::Var(q(Some("p"), "x"))]);
        assert_eq!(lex("$ ").unwrap_err(), LexError::VarRefError);
        assert_eq!(lex("$1").unwrap_err(), LexError::VarRefError);
        assert_eq!(lex("$p: x").unwrap_err(), LexError::VarRefError);
        assert_eq!(lex("$:x").unwrap_err(), LexError::VarRefError);
    }

    #[test]
    fn comparison_operators() {
        assert_eq!(lex("a = b").unwrap()[1], Token::Eq);
        assert_eq!(lex("a != b").unwrap()[1], Token::Neq);
        assert_eq!(lex("a < b").unwrap()[1], Token::Lt);
        assert_eq!(lex("a <= b").unwrap()[1], Token::Le);
        assert_eq!(lex("a > b").unwrap()[1], Token::Gt);
        assert_eq!(lex("a >= b").unwrap()[1], Token::Ge);
        // "==" is two Eq tokens (libxml2 consumes one '=' at a time)
        assert_eq!(lex("==").unwrap(), vec![Token::Eq, Token::Eq]);
        // lone '!' is an error
        assert_eq!(lex("!").unwrap_err(), LexError::ExprError);
    }

    #[test]
    fn punctuation_and_colons() {
        assert_eq!(lex("(").unwrap(), vec![Token::LParen]);
        assert_eq!(lex(")").unwrap(), vec![Token::RParen]);
        assert_eq!(lex("[").unwrap(), vec![Token::LBracket]);
        assert_eq!(lex("]").unwrap(), vec![Token::RBracket]);
        assert_eq!(lex(",").unwrap(), vec![Token::Comma]);
        assert_eq!(lex("|").unwrap(), vec![Token::Pipe]);
        assert_eq!(lex("::").unwrap(), vec![Token::ColonColon]);
        // lone ':' is an error
        assert_eq!(lex(":").unwrap_err(), LexError::ExprError);
        assert_eq!(lex(":x").unwrap_err(), LexError::ExprError);
        assert_eq!(lex("a:").unwrap_err(), LexError::ExprError);
        assert_eq!(lex("a::b").unwrap_err(), LexError::ExprError);
    }

    #[test]
    fn whitespace_handling() {
        assert_eq!(lex("  a  ").unwrap().len(), 1);
        assert_eq!(lex("a\n\t\r b").unwrap().len(), 2);
        assert_eq!(lex("").unwrap(), vec![]);
        assert_eq!(lex("   ").unwrap(), vec![]);
    }

    #[test]
    fn complex_expressions() {
        // child::text()[position()=last()]
        let toks = lex("child::text()[position()=last()]").unwrap();
        assert_eq!(toks[0], Token::Axis(Axis::Child));
        assert_eq!(toks[1], Token::ColonColon);
        assert_eq!(toks[2], Token::NodeType(NodeType::Text));
        assert_eq!(toks[3], Token::LBracket);
        assert_eq!(toks[4], Token::Function(q(None, "position")));
        assert_eq!(toks[7], Token::Eq);
        assert_eq!(toks[11], Token::RBracket);
        // a[1]/b[@c='d']  →  a [ 1 ] / b [ @ c = 'd' ]  = 12 tokens
        let toks = lex("a[1]/b[@c='d']").unwrap();
        assert_eq!(toks.len(), 12);
    }

    #[test]
    fn trailing_garbage_is_two_tokens() {
        // "a b" lexes to two NameTests; the parser rejects the adjacency
        assert_eq!(lex("a b").unwrap().len(), 2);
        // ".5.5" → two numbers
        assert_eq!(lex(".5.5").unwrap().len(), 2);
    }

    #[test]
    fn unicode_name_chars() {
        fn named(local: &str) -> Token {
            Token::NameTest(NameTest::Named {
                prefix: None,
                local: local.into(),
            })
        }
        // corpus: bug-155 select="Ältestenrat" (U+00C4 BaseChar)
        assert_eq!(lex("Ältestenrat").unwrap(), vec![named("Ältestenrat")]);
        // corpus: test-12.4-1 namespace::äöü (Latin-1 letters)
        assert_eq!(lex("äöü").unwrap(), vec![named("äöü")]);
        // Ideographic: bug-142's 日本 prefix
        assert_eq!(lex("日本").unwrap(), vec![named("日本")]);
        assert_eq!(
            lex("日本:x").unwrap(),
            vec![Token::NameTest(NameTest::Named {
                prefix: Some("日本".into()),
                local: "x".into(),
            })]
        );
        // combining mark: continuation only, never a start
        assert_eq!(lex("a\u{0300}").unwrap(), vec![named("a\u{0300}")]);
        assert_eq!(lex("\u{0300}").unwrap_err(), LexError::ExprError);
        // extender U+00B7: continuation (NOT Unicode Alphabetic)
        assert_eq!(lex("a\u{00B7}b").unwrap(), vec![named("a\u{00B7}b")]);
        // Arabic-Indic digit: continuation
        assert_eq!(lex("a\u{0660}").unwrap(), vec![named("a\u{0660}")]);
        // Ideographic letters (libxml2's 4th-edition class)
        assert_eq!(lex("\u{3007}").unwrap(), vec![named("\u{3007}")]);
        assert_eq!(lex("\u{3021}").unwrap(), vec![named("\u{3021}")]);
        // ª U+00AA: Unicode Alphabetic but NOT an XML letter → rejected
        assert_eq!(lex("\u{00AA}").unwrap_err(), LexError::ExprError);
        // U+FF10: Unicode digit but NOT an XML digit → rejected
        assert_eq!(lex("a\u{FF10}").unwrap_err(), LexError::ExprError);
        // underscore start still works
        assert_eq!(lex("_a").unwrap(), vec![named("_a")]);
    }
}
