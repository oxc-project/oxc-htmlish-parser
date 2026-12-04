//! Astro's frontmatter and expressions.
//!
//! - The frontmatter, found as its compiler finds it (`scan_astro_frontmatter` of withastro/oxc's `astro/parse.rs`):
//!   the first `---` before any `<`, `{` or `}` opens it, wherever it is on its line,
//!   and the first `---` outside a string, a template literal, a comment and a regular expression closes it.
//! - An expression's end, and its markup chunks, found by a JS lexer:
//!   strings, template literals, comments, regular expressions and braces, and whether an operand comes next,
//!   which tells a regular expression from a division and markup from a comparison, as its compiler's parser tells them.
//!
//! NOTE: The lexer approximates what the compiler's `oxc_parser` decides from its grammar
//! (whether an operand comes next, type arguments), and the differential keeps the two in step.
//! Sharing them takes a parser-level API, not `oxc_parser`'s lexer, which leaves those decisions to its parser:
//! - parse an expression from an offset up to the `}` (or backtick) that closes it, and return where that is;
//! - call a hook where a primary expression starts with `<`, for this crate to read the markup and the parser to resume after it.
//!
//! A trait here could take such a reader, injected by a caller that has `oxc_parser`, with this lexer as the default,
//! so that this crate does not depend on it.

use memchr::memchr3;

use super::*;

/// What ends a chunk's markup ([`NodeKind::AstroChunk`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Chunk {
    /// Anything but whitespace and a sibling after one: JS follows.
    Js,
    /// The expression's `}` ([`AstroExpression::markup`]).
    Markup,
}

impl Builder<'_> {
    /// The frontmatter as the first node, after the text before its opening fence, if any.
    pub(super) fn frontmatter(&mut self) {
        let Some((open, close)) = fences(self.bytes) else { return };
        self.push_text(0, open);
        let code = span(open + 3, close);
        self.push(NodeKind::AstroFrontmatter(AstroFrontmatter { code }), span(open, close + 3));
        self.pos = close + 3;
    }

    /// The expression at `open`, a `{` or, in an attribute's value, a template literal's backtick:
    /// its node and where its closing delimiter is.
    /// An attribute's is none of the element's children (its parent is set once the element's node is).
    pub(super) fn expression(&mut self, open: usize, attribute: bool) -> PResult<(NodeId, usize)> {
        let kind =
            NodeKind::AstroExpression(AstroExpression { code: span(open, open), markup: false });
        let id = if attribute {
            self.nodes.push(Node {
                kind,
                span: span(open, open),
                parent: None,
                next: None,
                first_child: None,
                last_child: None,
            });
            NodeId::from_index(self.nodes.len() - 1)
        } else {
            self.push(kind, span(open, open))
        };
        let first = self.skip_js_trivia(open + 1);
        let markup = !attribute && self.at_chunk_start(first);
        let close = if markup { self.chunk(id, first, Chunk::Markup)? } else { self.js(id, open)? };
        let code =
            if self.bytes[open] == b'`' { span(open, close + 1) } else { span(open + 1, close) };
        let node = &mut self.nodes[id.index()];
        node.kind = NodeKind::AstroExpression(AstroExpression { code, markup });
        node.span = span(open, close + 1);
        Ok((id, close))
    }

    /// Lexes JS from `open`, a `{` or a template literal's backtick, up to its closing delimiter, and returns where that is;
    /// each chunk becomes a child of `expression`.
    fn js(&mut self, expression: NodeId, open: usize) -> PResult<usize> {
        let template = self.bytes[open] == b'`';
        let unterminated = || error(DiagnosticKind::UnterminatedExpression, span(open, open + 1));
        let bytes = self.bytes;
        // One per open template literal: 0 in its text, the brace depth in its `${}`
        let mut templates: Vec<u32> = if template { vec![0] } else { vec![] };
        // Braces open outside template literals
        let mut braces = 0u32;
        let mut operand = true;
        // The last token was a `.`: a keyword after it is a property name
        let mut dot = false;
        let mut i = open + 1;
        loop {
            if templates.last() == Some(&0) {
                let Some(k) = memchr3(b'`', b'\\', b'$', &bytes[i..]) else {
                    return unterminated();
                };
                i += k;
                match bytes[i] {
                    b'\\' => i += 2,
                    b'`' => {
                        templates.pop();
                        if template && templates.is_empty() {
                            return Ok(i);
                        }
                        operand = false;
                        i += 1;
                    }
                    _ if bytes.get(i + 1) == Some(&b'{') => {
                        *templates.last_mut().expect("in a template") = 1;
                        operand = true;
                        i += 2;
                    }
                    _ => i += 1,
                }
                continue;
            }
            let Some(&b) = bytes.get(i) else { return unterminated() };
            if b == b'/'
                && let Some(end) = self.comment_end(i)
            {
                i = end;
                continue;
            }
            let next = bytes.get(i + 1).copied();
            let was_dot = std::mem::take(&mut dot);
            match b {
                b'}' => {
                    match templates.last_mut() {
                        Some(depth) => *depth -= 1,
                        None if braces == 0 => return Ok(i),
                        None => braces -= 1,
                    }
                    operand = false;
                    i += 1;
                }
                b'{' => {
                    match templates.last_mut() {
                        Some(depth) => *depth += 1,
                        None => braces += 1,
                    }
                    operand = true;
                    i += 1;
                }
                b'\'' | b'"' => {
                    i += 1;
                    loop {
                        match bytes.get(i) {
                            // A line break ends it unclosed, which no expression parses
                            None | Some(b'\n') => return unterminated(),
                            Some(b'\\') => i += 2,
                            Some(&c) if c == b => break,
                            _ => i += 1,
                        }
                    }
                    i += 1;
                    operand = false;
                }
                b'`' => {
                    templates.push(0);
                    i += 1;
                }
                b'/' if operand => {
                    let Some(end) = regex_end(bytes, i) else { return unterminated() };
                    i = end;
                    operand = false;
                }
                b'<' if operand && next == Some(b'>') => {
                    return error(DiagnosticKind::AstroFragment, span(i, i + 2));
                }
                b'<' if operand && self.at_chunk_start(i) => {
                    i = self.chunk(expression, i, Chunk::Js)?;
                    operand = false;
                }
                b')' | b']' => {
                    operand = false;
                    i += 1;
                }
                b'+' | b'-' if next == Some(b) => {
                    // Postfix, more often than not
                    operand = false;
                    i += 2;
                }
                b'.' => {
                    dot = next != Some(b'.');
                    operand = true;
                    i += 1;
                }
                b if is_js_identifier_part(b) => {
                    let start = i;
                    i = self.skip(i, is_js_identifier_part);
                    operand = !was_dot && before_operand(&bytes[start..i]);
                }
                b if b.is_ascii_whitespace() => {
                    dot = was_dot;
                    i += 1;
                }
                _ => {
                    operand = true;
                    i += 1;
                }
            }
        }
    }

    /// Where the JS comment at `at` ends, the source's end for an unclosed `/*`; `None` for no comment.
    fn comment_end(&self, at: usize) -> Option<usize> {
        let len = self.bytes.len();
        match self.bytes.get(at..at + 2)? {
            b"//" => Some(self.find(at, len, b"\n").unwrap_or(len)),
            b"/*" => Some(self.find(at + 2, len, b"*/").map_or(len, |end| end + 2)),
            _ => None,
        }
    }

    /// Past the whitespace and JS comments at `at`.
    fn skip_js_trivia(&self, mut at: usize) -> usize {
        loop {
            at = self.skip_ws(at);
            match self.comment_end(at) {
                Some(end) => at = end,
                None => return at,
            }
        }
    }

    /// `<` at `at` starts markup where an operand goes: a name (one JS starts an identifier with, as its compiler reads it,
    /// `<日本>` too) or a comment; not type parameters (`<T,>`, `<T extends U>`).
    fn at_chunk_start(&self, at: usize) -> bool {
        let bytes = self.bytes;
        if bytes.get(at) != Some(&b'<') {
            return false;
        }
        let name = at + 1;
        match bytes.get(name) {
            Some(&b) if is_js_identifier_start(b) => {
                let after = self.skip_ws(self.skip(name, is_js_identifier_part));
                !(bytes.get(after) == Some(&b',')
                    || (bytes[after..].starts_with(b"extends")
                        && bytes.get(after + 7).is_some_and(u8::is_ascii_whitespace)))
            }
            Some(b'!') => bytes[name..].starts_with(b"!--"),
            _ => false,
        }
    }

    /// The chunk at `start` (at a `<`) as a child of `expression`, read up to where `end` says it ends, which is returned.
    fn chunk(&mut self, expression: NodeId, start: usize, end: Chunk) -> PResult<usize> {
        let id = self.push_under(expression, NodeKind::AstroChunk, span(start, start));
        let mut sub = self.sub(id, start, self.bytes.len());
        let read = sub.run_chunk(start, end);
        self.nodes = sub.nodes;
        let end = read?;
        self.nodes[id.index()].span = span(start, end);
        Ok(end)
    }

    /// A chunk's nodes from `start`, up to where `end` says it ends.
    fn run_chunk(&mut self, start: usize, end: Chunk) -> PResult<usize> {
        loop {
            if self.stack.is_empty() {
                match end {
                    // Whitespace, then a sibling; JS otherwise
                    Chunk::Js if self.pos > start => {
                        let next = self.skip_ws(self.pos);
                        if !self.at_chunk_start(next) {
                            return Ok(self.pos);
                        }
                        self.push_text(self.pos, next);
                        self.pos = next;
                    }
                    Chunk::Markup if self.byte(self.pos) == Some(b'}') => return Ok(self.pos),
                    _ => {}
                }
                // A name markup does not start but JS does
                if end == Chunk::Js
                    && self
                        .byte(self.pos + 1)
                        .is_some_and(|b| b >= 0x80 || matches!(b, b'_' | b'$'))
                {
                    self.start_tag()?;
                    continue;
                }
            }
            match self.byte(self.pos) {
                None => break,
                Some(b'}') => {
                    return error(DiagnosticKind::UnexpectedBrace, span(self.pos, self.pos + 1));
                }
                _ if self.at_markup(self.pos) => self.markup()?,
                _ => self.text(self.bytes.len(), true)?,
            }
        }
        match self.stack.last() {
            Some(open) => {
                let at = self.nodes[open.id.index()].span.start as usize;
                error(DiagnosticKind::UnclosedElement, span(at, at + 1))
            }
            None => error(DiagnosticKind::UnterminatedExpression, span(start, start + 1)),
        }
    }
}

/// A keyword an operand follows: a `/` after one starts a regular expression, a `<` markup.
fn before_operand(word: &[u8]) -> bool {
    matches!(
        word,
        b"in"
            | b"of"
            | b"instanceof"
            | b"typeof"
            | b"void"
            | b"delete"
            | b"new"
            | b"return"
            | b"throw"
            | b"case"
            | b"do"
            | b"else"
            | b"await"
            | b"yield"
    )
}

/// Where the regular expression at `at` (its `/`) ends, its flags included; `None` when a line break comes first.
fn regex_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut class = false;
    let mut i = at + 1;
    loop {
        match *bytes.get(i)? {
            b'\n' | b'\r' => return None,
            b'\\' => i += 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => break,
            _ => {}
        }
        i += 1;
    }
    i += 1;
    while bytes.get(i).is_some_and(|&b| is_identifier_part(b)) {
        i += 1;
    }
    Some(i)
}

/// Where the opening and the closing `---` start.
fn fences(bytes: &[u8]) -> Option<(usize, usize)> {
    let before_markup =
        memchr::memchr3(b'<', b'{', b'}', bytes).map_or(bytes, |stop| &bytes[..stop]);
    let open = memchr::memmem::find(before_markup, b"---")?;
    let from = open + 3;
    closing_fence(&bytes[from..]).map(|close| (open, from + close))
}

/// The first `---` outside strings, template literals, comments and regular expressions in `code`.
///
/// Read as the compiler's `find_closing_fence` reads it: a `/` starts a regular expression unless
/// an identifier's or a number's character, `)`, `]` or a string's or a template literal's end is the last before it, whitespace aside;
/// a line break ends a string or a regular expression it does not close.
fn closing_fence(code: &[u8]) -> Option<usize> {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Code,
        /// In a string, closed by its quote.
        Quote(u8),
        Template,
        /// In a template literal's `${}`.
        Substitution,
        LineComment,
        BlockComment,
        Regex,
        RegexClass,
    }
    use State::{
        BlockComment, Code, LineComment, Quote, Regex, RegexClass, Substitution, Template,
    };

    let mut state = Code;
    // One per open template literal: 0 in its text, the brace depth in its `${}`
    let mut templates: Vec<u32> = vec![];
    // The state a string, a comment or a regular expression returns to: in a `${}` while a template literal is open
    let back = |templates: &Vec<u32>| if templates.is_empty() { Code } else { Substitution };
    let mut regex = true;
    let mut i = 0;
    while i < code.len() {
        let b = code[i];
        let next = code.get(i + 1).copied();
        match state {
            Code | Substitution => match b {
                b'-' if state == Code && code[i..].starts_with(b"---") => return Some(i),
                b'\'' | b'"' => {
                    state = Quote(b);
                    regex = true;
                }
                b'`' => {
                    templates.push(0);
                    state = Template;
                    regex = true;
                }
                b'/' if next == Some(b'/') => {
                    state = LineComment;
                    i += 1;
                }
                b'/' if next == Some(b'*') => {
                    state = BlockComment;
                    i += 1;
                }
                b'/' if regex => state = Regex,
                b'{' if state == Substitution => {
                    *templates.last_mut().expect("in a template") += 1;
                    regex = true;
                }
                b'}' if state == Substitution => {
                    let depth = templates.last_mut().expect("in a template");
                    *depth -= 1;
                    if *depth == 0 {
                        state = Template;
                    }
                    regex = false;
                }
                b')' | b']' => regex = false,
                b if is_identifier_part(b) => regex = false,
                b' ' | b'\t' => {}
                _ => regex = true,
            },
            Quote(quote) => {
                if b == b'\\' && next.is_some() {
                    i += 1;
                } else if b == quote {
                    state = back(&templates);
                    regex = false;
                } else if matches!(b, b'\n' | b'\r') {
                    state = back(&templates);
                    regex = true;
                }
            }
            Template => {
                if b == b'\\' && next.is_some() {
                    i += 1;
                } else if b == b'$' && next == Some(b'{') {
                    *templates.last_mut().expect("in a template") = 1;
                    state = Substitution;
                    regex = true;
                    i += 1;
                } else if b == b'`' {
                    templates.pop();
                    state = if templates.is_empty() { Code } else { Substitution };
                    regex = false;
                }
            }
            LineComment => {
                if b == b'\n' {
                    state = back(&templates);
                    regex = true;
                }
            }
            BlockComment => {
                if b == b'*' && next == Some(b'/') {
                    state = back(&templates);
                    i += 1;
                }
            }
            Regex | RegexClass => {
                if b == b'\\' && next.is_some() {
                    i += 1;
                } else if matches!(b, b'\n' | b'\r') {
                    state = back(&templates);
                    regex = true;
                } else if state == RegexClass {
                    if b == b']' {
                        state = Regex;
                    }
                } else if b == b'[' {
                    state = RegexClass;
                } else if b == b'/' {
                    state = back(&templates);
                    regex = false;
                    // Its flags
                    while code.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
                        i += 1;
                    }
                }
            }
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::fences;

    #[test]
    fn frontmatter_fences() {
        for (source, expected) in [
            ("---\na\n---\n<p/>", Some((0, 6))),
            // Anywhere on its line, text before it
            ("x ---\na; ---", Some((2, 9))),
            // Markup or an expression before it: none
            ("<p/>\n---\na\n---", None),
            ("{a}\n---\na\n---", None),
            // Unclosed: none
            ("---\na", None),
            // Not in strings, template literals (nested, through `${}`), comments, regular expressions
            ("---\na = '---';\n---", Some((0, 15))),
            ("---\na = `\n---\n${b + `---${c}`}`;\n---", Some((0, 33))),
            ("---\n// ---\n/* --- */\n---", Some((0, 21))),
            ("---\na = /[/]---/g;\n---", Some((0, 19))),
            // A division
            ("---\na = b / 2;---", Some((0, 14))),
            // A line break ends a regular expression it does not close
            ("---\na = /x\n---", Some((0, 11))),
        ] {
            assert_eq!(fences(source.as_bytes()), expected, "{source:?}");
        }
    }
}
