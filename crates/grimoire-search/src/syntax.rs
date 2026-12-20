//! Query text → syntax tree (SRCH-01, SRCH-02, SRCH-03).
//!
//! Grammar (AND binds tighter than OR, juxtaposition means AND):
//!
//! ```text
//! query  := or?
//! or     := and ("or" and)*
//! and    := unary ("and"? unary)*
//! unary  := "-" unary | "(" or ")" | term
//! term   := key op value | word | "quoted phrase"
//! op     := ":" | "=" | "!=" | "<" | "<=" | ">" | ">="
//! ```
//!
//! Keys are not checked here (see [`crate::filter`]); this layer only knows the
//! shape of the text. Every node carries a byte span so errors can be shown
//! inline.

use std::fmt;

/// A byte range in the query text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Span { start, end }
    }

    fn join(self, other: Span) -> Span {
        Span::new(self.start.min(other.start), self.end.max(other.end))
    }
}

/// A comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    /// `:`, whose meaning depends on the key (contains, at least, fits in…).
    Colon,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Op {
    pub fn as_str(self) -> &'static str {
        match self {
            Op::Colon => ":",
            Op::Eq => "=",
            Op::Ne => "!=",
            Op::Lt => "<",
            Op::Le => "<=",
            Op::Gt => ">",
            Op::Ge => ">=",
        }
    }
}

impl fmt::Display for Op {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A leaf: `key op value`, or a plain word / quoted phrase when `key` is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    /// The key as typed (not lowercased).
    pub key: Option<String>,
    pub op: Op,
    /// The value with quotes removed and escapes resolved.
    pub value: String,
    /// The value was written in double quotes.
    pub quoted: bool,
    /// The whole term, including the key.
    pub span: Span,
    pub key_span: Span,
    pub value_span: Span,
}

/// Syntax tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    And(Vec<Node>, Span),
    Or(Vec<Node>, Span),
    Not(Box<Node>, Span),
    Term(Term),
}

impl Node {
    pub fn span(&self) -> Span {
        match self {
            Node::And(_, s) | Node::Or(_, s) | Node::Not(_, s) => *s,
            Node::Term(t) => t.span,
        }
    }

    /// The query's top-level conjuncts: the children of a top-level AND, or the
    /// node itself.
    pub fn conjuncts(&self) -> &[Node] {
        match self {
            Node::And(children, _) => children,
            other => std::slice::from_ref(other),
        }
    }
}

/// A problem with the query text, with the span to underline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryError {
    pub message: String,
    pub span: Span,
}

impl QueryError {
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        QueryError {
            message: message.into(),
            span,
        }
    }
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} (at {}..{})",
            self.message, self.span.start, self.span.end
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    LParen,
    RParen,
    Minus,
    Or,
    And,
    Term(Term),
}

#[derive(Debug, Clone)]
struct Token {
    tok: Tok,
    span: Span,
}

fn is_key_char(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

/// Reads an operator at `s`, returning it and its byte length.
fn read_op(s: &str) -> Option<(Op, usize)> {
    let two = s.get(..2);
    match two {
        Some("<=") => return Some((Op::Le, 2)),
        Some(">=") => return Some((Op::Ge, 2)),
        Some("!=") => return Some((Op::Ne, 2)),
        _ => {}
    }
    match s.chars().next()? {
        ':' => Some((Op::Colon, 1)),
        '=' => Some((Op::Eq, 1)),
        '<' => Some((Op::Lt, 1)),
        '>' => Some((Op::Gt, 1)),
        _ => None,
    }
}

/// Reads a quoted string starting at the opening quote. Returns the unescaped
/// text and the byte length including both quotes.
fn read_quoted(s: &str, at: usize) -> Result<(String, usize), QueryError> {
    let mut out = String::new();
    let mut chars = s.char_indices().skip(1);
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Ok((out, i + 1)),
            '\\' => match chars.next() {
                Some((_, next)) => out.push(next),
                None => break,
            },
            other => out.push(other),
        }
    }
    Err(QueryError::new(
        "This quote is never closed.",
        Span::new(at, at + 1),
    ))
}

/// Reads an unquoted run up to whitespace or a closing parenthesis.
fn read_bare(s: &str) -> usize {
    s.char_indices()
        .find(|&(_, c)| c.is_whitespace() || c == ')' || c == '(')
        .map_or(s.len(), |(i, _)| i)
}

fn lex(input: &str) -> Result<Vec<Token>, QueryError> {
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < input.len() {
        let rest = &input[i..];
        let Some(c) = rest.chars().next() else { break };
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        let single = |tok| Token {
            tok,
            span: Span::new(i, i + 1),
        };
        match c {
            '(' => {
                tokens.push(single(Tok::LParen));
                i += 1;
                continue;
            }
            ')' => {
                tokens.push(single(Tok::RParen));
                i += 1;
                continue;
            }
            '-' if rest[1..].chars().next().is_some_and(|n| !n.is_whitespace()) => {
                tokens.push(single(Tok::Minus));
                i += 1;
                continue;
            }
            '"' => {
                let (value, len) = read_quoted(rest, i)?;
                let span = Span::new(i, i + len);
                tokens.push(Token {
                    tok: Tok::Term(Term {
                        key: None,
                        op: Op::Colon,
                        value,
                        quoted: true,
                        span,
                        key_span: Span::new(i, i),
                        value_span: span,
                    }),
                    span,
                });
                i += len;
                continue;
            }
            _ => {}
        }

        // key + operator?
        let key_len = rest
            .char_indices()
            .find(|&(_, c)| !is_key_char(c))
            .map_or(rest.len(), |(j, _)| j);
        if key_len > 0
            && let Some((op, op_len)) = read_op(&rest[key_len..])
        {
            let key = &rest[..key_len];
            let value_at = i + key_len + op_len;
            let value_rest = &input[value_at..];
            let (value, value_len, quoted) = if value_rest.starts_with('"') {
                let (v, len) = read_quoted(value_rest, value_at)?;
                (v, len, true)
            } else {
                let len = read_bare(value_rest);
                (value_rest[..len].to_owned(), len, false)
            };
            let end = value_at + value_len;
            let span = Span::new(i, end);
            tokens.push(Token {
                tok: Tok::Term(Term {
                    key: Some(key.to_owned()),
                    op,
                    value,
                    quoted,
                    span,
                    key_span: Span::new(i, i + key_len),
                    value_span: Span::new(value_at, end),
                }),
                span,
            });
            i = end;
            continue;
        }

        // A plain word.
        let len = read_bare(rest).max(c.len_utf8());
        let word = &rest[..len];
        let span = Span::new(i, i + len);
        let tok = if word.eq_ignore_ascii_case("or") {
            Tok::Or
        } else if word.eq_ignore_ascii_case("and") {
            Tok::And
        } else {
            Tok::Term(Term {
                key: None,
                op: Op::Colon,
                value: word.to_owned(),
                quoted: false,
                span,
                key_span: Span::new(i, i),
                value_span: span,
            })
        };
        tokens.push(Token { tok, span });
        i += len;
    }
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    len: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn end_span(&self) -> Span {
        Span::new(self.len, self.len)
    }

    fn or(&mut self) -> Result<Node, QueryError> {
        let first = self.and()?;
        let mut items = vec![first];
        while let Some(Token { tok: Tok::Or, span }) = self.peek() {
            let or_span = *span;
            self.pos += 1;
            if !self.starts_unary() {
                return Err(QueryError::new("Expected something after OR.", or_span));
            }
            items.push(self.and()?);
        }
        Ok(collapse(items, Node::Or))
    }

    fn starts_unary(&self) -> bool {
        matches!(
            self.peek().map(|t| &t.tok),
            Some(Tok::Minus | Tok::LParen | Tok::Term(_))
        )
    }

    fn and(&mut self) -> Result<Node, QueryError> {
        let mut items = vec![self.unary()?];
        loop {
            match self.peek().map(|t| (&t.tok, t.span)) {
                Some((Tok::And, span)) => {
                    self.pos += 1;
                    if !self.starts_unary() {
                        return Err(QueryError::new("Expected something after AND.", span));
                    }
                    items.push(self.unary()?);
                }
                Some((Tok::Minus | Tok::LParen | Tok::Term(_), _)) => items.push(self.unary()?),
                _ => break,
            }
        }
        Ok(collapse(items, Node::And))
    }

    fn unary(&mut self) -> Result<Node, QueryError> {
        let Some(token) = self.peek().cloned() else {
            return Err(QueryError::new(
                "The query ends too early.",
                self.end_span(),
            ));
        };
        self.pos += 1;
        match token.tok {
            Tok::Minus => {
                let inner = self.unary()?;
                let span = token.span.join(inner.span());
                Ok(Node::Not(Box::new(inner), span))
            }
            Tok::LParen => {
                if matches!(self.peek().map(|t| &t.tok), Some(Tok::RParen)) {
                    return Err(QueryError::new("These parentheses are empty.", token.span));
                }
                let inner = self.or()?;
                match self.peek() {
                    Some(Token {
                        tok: Tok::RParen,
                        span,
                    }) => {
                        let close = *span;
                        self.pos += 1;
                        Ok(with_span(inner, token.span.join(close)))
                    }
                    _ => Err(QueryError::new(
                        "This parenthesis is never closed.",
                        token.span,
                    )),
                }
            }
            Tok::Term(term) => Ok(Node::Term(term)),
            Tok::RParen => Err(QueryError::new(
                "This parenthesis has no opening match.",
                token.span,
            )),
            Tok::Or | Tok::And => Err(QueryError::new(
                "Expected a search term before this.",
                token.span,
            )),
        }
    }
}

/// Parentheses widen the span of a group so errors underline all of it.
fn with_span(node: Node, span: Span) -> Node {
    match node {
        Node::And(c, _) => Node::And(c, span),
        Node::Or(c, _) => Node::Or(c, span),
        other => other,
    }
}

fn collapse(mut items: Vec<Node>, make: fn(Vec<Node>, Span) -> Node) -> Node {
    if items.len() == 1 {
        return items.remove(0);
    }
    let span = items
        .iter()
        .map(Node::span)
        .reduce(Span::join)
        .unwrap_or_default();
    make(items, span)
}

/// Parses a query. An empty (or all-whitespace) query is `Ok(None)`.
pub fn parse(input: &str) -> Result<Option<Node>, QueryError> {
    let tokens = lex(input)?;
    if tokens.is_empty() {
        return Ok(None);
    }
    let mut parser = Parser {
        tokens,
        pos: 0,
        len: input.len(),
    };
    let node = parser.or()?;
    if let Some(token) = parser.peek() {
        let message = match token.tok {
            Tok::RParen => "This parenthesis has no opening match.",
            _ => "Unexpected text here.",
        };
        return Err(QueryError::new(message, token.span));
    }
    Ok(Some(node))
}

/// Writes a value so that [`parse`] reads it back unchanged.
pub fn quote_value(value: &str) -> String {
    let needs_quotes = value.is_empty()
        || value
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '(' | ')'));
    if needs_quotes {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        value.to_owned()
    }
}

/// Prints a tree back as query text (canonical spacing, explicit parentheses
/// around nested OR groups).
pub fn to_text(node: &Node) -> String {
    match node {
        Node::Term(t) => match &t.key {
            Some(k) => format!("{k}{}{}", t.op, quote_value(&t.value)),
            None if t.quoted => {
                let escaped = t.value.replace('\\', "\\\\").replace('"', "\\\"");
                format!("\"{escaped}\"")
            }
            None => t.value.clone(),
        },
        Node::Not(inner, _) => match **inner {
            Node::Term(_) | Node::Not(..) => format!("-{}", to_text(inner)),
            _ => format!("-({})", to_text(inner)),
        },
        Node::And(children, _) => children
            .iter()
            .map(|c| match c {
                Node::Or(..) => format!("({})", to_text(c)),
                _ => to_text(c),
            })
            .collect::<Vec<_>>()
            .join(" "),
        Node::Or(children, _) => children
            .iter()
            .map(to_text)
            .collect::<Vec<_>>()
            .join(" or "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(q: &str) -> Node {
        match parse(q) {
            Ok(Some(n)) => n,
            other => panic!("{q:?} did not parse: {other:?}"),
        }
    }

    fn err(q: &str) -> QueryError {
        match parse(q) {
            Err(e) => e,
            Ok(n) => panic!("{q:?} parsed unexpectedly: {n:?}"),
        }
    }

    /// Compact rendering of the tree shape for assertions.
    fn shape(n: &Node) -> String {
        match n {
            Node::Term(t) => match &t.key {
                Some(k) => format!("{k}{}{}", t.op, t.value),
                None if t.quoted => format!("\"{}\"", t.value),
                None => t.value.clone(),
            },
            Node::Not(inner, _) => format!("NOT({})", shape(inner)),
            Node::And(c, _) => format!(
                "AND({})",
                c.iter().map(shape).collect::<Vec<_>>().join(", ")
            ),
            Node::Or(c, _) => format!("OR({})", c.iter().map(shape).collect::<Vec<_>>().join(", ")),
        }
    }

    fn s(q: &str) -> String {
        shape(&p(q))
    }

    #[test]
    fn empty_query_is_none() {
        assert_eq!(parse(""), Ok(None));
        assert_eq!(parse("   \t "), Ok(None));
    }

    #[test]
    fn plain_words_and_phrases() {
        assert_eq!(s("bolt"), "bolt");
        assert_eq!(s("lightning bolt"), "AND(lightning, bolt)");
        assert_eq!(s("\"lightning bolt\""), "\"lightning bolt\"");
        assert_eq!(s("urza's"), "urza's");
        assert_eq!(s("Æther"), "Æther");
    }

    #[test]
    fn every_operator() {
        for (q, expected) in [
            ("mv:3", Op::Colon),
            ("mv=3", Op::Eq),
            ("mv!=3", Op::Ne),
            ("mv<3", Op::Lt),
            ("mv<=3", Op::Le),
            ("mv>3", Op::Gt),
            ("mv>=3", Op::Ge),
        ] {
            let Node::Term(t) = p(q) else {
                panic!("{q} is not a term")
            };
            assert_eq!(t.op, expected, "{q}");
            assert_eq!(t.key.as_deref(), Some("mv"));
            assert_eq!(t.value, "3");
        }
    }

    #[test]
    fn quoted_values_and_escapes() {
        let Node::Term(t) = p(r#"o:"draw a card""#) else {
            panic!()
        };
        assert_eq!(t.value, "draw a card");
        assert!(t.quoted);
        assert_eq!(t.span, Span::new(0, 15));
        assert_eq!(t.value_span, Span::new(2, 15));
        let Node::Term(t) = p(r#"o:"say \"hi\"""#) else {
            panic!()
        };
        assert_eq!(t.value, "say \"hi\"");
        assert_eq!(s(r#"o:"~ deals 3""#), "o:~ deals 3");
    }

    #[test]
    fn values_keep_symbols() {
        assert_eq!(s("m:{2}{W}{W}"), "m:{2}{W}{W}");
        assert_eq!(s("m:{W/U}"), "m:{W/U}");
        assert_eq!(s("pow>-1"), "pow>-1");
        assert_eq!(s("usd<0.5"), "usd<0.5");
        assert_eq!(s("o:+1/+1"), "o:+1/+1");
    }

    #[test]
    fn precedence_and_binds_tighter_than_or() {
        assert_eq!(s("a b or c"), "OR(AND(a, b), c)");
        assert_eq!(s("a or b c"), "OR(a, AND(b, c))");
        assert_eq!(s("a or b or c"), "OR(a, b, c)");
        assert_eq!(s("a AND b OR c"), "OR(AND(a, b), c)");
        assert_eq!(s("a and b"), "AND(a, b)");
    }

    #[test]
    fn parentheses_and_negation() {
        assert_eq!(s("(a or b) c"), "AND(OR(a, b), c)");
        assert_eq!(s("-t:creature"), "NOT(t:creature)");
        assert_eq!(s("-(a or b)"), "NOT(OR(a, b))");
        assert_eq!(s("--a"), "NOT(NOT(a))");
        assert_eq!(s("t:elf -t:legendary"), "AND(t:elf, NOT(t:legendary))");
        assert_eq!(s("((a))"), "a");
        // A dash followed by a space is a word, not a negation.
        assert_eq!(s("a - b"), "AND(a, -, b)");
    }

    #[test]
    fn keys_are_case_preserved_and_or_is_case_insensitive() {
        assert_eq!(s("T:Elf Or C:G"), "OR(T:Elf, C:G)");
    }

    #[test]
    fn spans_point_at_terms() {
        let n = p("t:elf  c:g");
        let spans: Vec<Span> = n.conjuncts().iter().map(Node::span).collect();
        assert_eq!(spans, vec![Span::new(0, 5), Span::new(7, 10)]);
        let Node::Term(t) = &n.conjuncts()[1] else {
            panic!()
        };
        assert_eq!(t.key_span, Span::new(7, 8));
        assert_eq!(t.value_span, Span::new(9, 10));
        assert_eq!(p("-(a b)").span(), Span::new(0, 6));
    }

    #[test]
    fn errors_have_spans() {
        assert_eq!(err("o:\"draw").span, Span::new(2, 3));
        assert_eq!(err("\"bolt").span, Span::new(0, 1));
        assert_eq!(err("(t:elf").span, Span::new(0, 1));
        assert_eq!(err("t:elf)").span, Span::new(5, 6));
        assert_eq!(err("a or").span, Span::new(2, 4));
        assert_eq!(err("or a").span, Span::new(0, 2));
        assert_eq!(err("a and").span, Span::new(2, 5));
        assert_eq!(err("()").span, Span::new(0, 1));
        assert!(err("a or").message.contains("OR"));
    }

    #[test]
    fn trailing_dash_is_a_word() {
        assert_eq!(s("a -"), "AND(a, -)");
    }

    #[test]
    fn empty_value_is_allowed_by_syntax() {
        // The filter layer reports "t: needs a value"; the parser keeps the term.
        let Node::Term(t) = p("t:") else { panic!() };
        assert_eq!(t.value, "");
        assert_eq!(t.value_span, Span::new(2, 2));
    }

    #[test]
    fn round_trips_through_text() {
        for q in [
            "bolt",
            "t:elf c>=g",
            "(t:elf or t:goblin) -c:r",
            r#"o:"draw a card" mv<=3"#,
            r#"o:"say \"hi\"""#,
            "-(a b) or c",
            "\"lightning bolt\" usd<1",
            "m:{2}{W/U} pow>=tou",
        ] {
            let first = p(q);
            let text = to_text(&first);
            let second = p(&text);
            assert_eq!(shape(&first), shape(&second), "{q} -> {text}");
        }
    }

    #[test]
    fn conjuncts_of_single_and_compound_queries() {
        assert_eq!(p("a").conjuncts().len(), 1);
        assert_eq!(p("a b c").conjuncts().len(), 3);
        assert_eq!(p("a or b").conjuncts().len(), 1);
    }

    #[test]
    fn quote_value_only_when_needed() {
        assert_eq!(quote_value("elf"), "elf");
        assert_eq!(quote_value("first strike"), "\"first strike\"");
        assert_eq!(quote_value(""), "\"\"");
        assert_eq!(quote_value("a\"b"), "\"a\\\"b\"");
    }
}
