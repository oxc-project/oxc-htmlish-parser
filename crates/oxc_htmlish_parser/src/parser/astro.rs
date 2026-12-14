//! Astro's frontmatter and expressions.
//!
//! - The frontmatter, found as its compiler finds it (`scan_astro_frontmatter` of withastro/oxc's `astro/parse.rs`):
//!   the first `---` before any `<`, `{` or `}` opens it, wherever it is on its line,
//!   and the first `---` outside a string, a template literal, a comment and a regular expression closes it.
//! - An expression's end, and its markup chunks, found by a JS lexer:
//!   strings, template literals, comments, regular expressions and brackets, and whether an operand comes next,
//!   which tells a regular expression from a division and markup from a comparison, as its compiler's parser tells them;
//!   a `)` closing a statement's head is followed by one ([`Open::Head`]).
//!
//! NOTE: The lexer approximates what the compiler's `oxc_parser` decides from its grammar
//! (whether an operand comes next, type arguments), and the differential keeps the two in step.
//! Sharing them takes a parser-level API, not `oxc_parser`'s lexer, which leaves those decisions to its parser:
//! - parse an expression from an offset up to the `}` (or backtick) that closes it, and return where that is
//!   (`parse_expression_at`, oxc #29124);
//! - call a hook where a primary expression starts with `<`, for this crate to read the markup and the parser to resume after it
//!   (none yet: a follow-up on the first).
//!
//! It is taken only for a reported misread that needs the grammar (AGENTS.md#scope).

use memchr::{memchr3, memchr3_iter};

use super::*;

/// Where an Astro expression is ([`Builder::expression`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// Among the children (`{a}` in text).
    Child,
    /// An attribute's value (`a={b}`, ``a=`b` ``).
    Value,
    /// An attribute's without a name: a shorthand's (`{a}`) or a spread's (`{...a}`).
    Nameless,
}

/// What ends a chunk's markup ([`NodeKind::AstroChunk`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Chunk {
    /// Anything but whitespace and a sibling after one: JS follows.
    Js,
    /// The expression's `}`, the whitespace before it aside ([`AstroExpressionKind::Markup`]).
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
    /// its node, where its closing delimiter is, and whether it is a spread's (`...` after the `{` and any comments, not in a value).
    /// An attribute's is none of the element's children (its parent is set once the element's node is).
    pub(super) fn expression(
        &mut self,
        open: usize,
        place: Place,
    ) -> PResult<(NodeId, usize, bool)> {
        let attribute = place != Place::Child;
        let kind = NodeKind::AstroExpression(AstroExpression::default());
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
        let markup = !attribute && self.chunk_name(first).is_some();
        let (close, top_level_comma) = if markup {
            // Past the whitespace after the chunk, which is code
            let end = self.chunk(id, first, Chunk::Markup)?;
            (self.skip_ws(end), false)
        } else {
            self.js(id, open)?
        };
        let backtick = self.bytes[open] == b'`';
        // Comments before the `...` too, as Astro's compiler reads them (`{/* c */ ...a}`): they stay between the `{` and the code
        let spread = place != Place::Value && !markup && self.bytes[first..].starts_with(b"...");
        let code = if backtick {
            span(open, close + 1)
        } else if spread {
            span(first + 3, close)
        } else {
            span(open + 1, close)
        };
        let kind = if markup {
            AstroExpressionKind::Markup
        } else if !backtick && first == close {
            AstroExpressionKind::Empty
        } else {
            AstroExpressionKind::Code { top_level_comma }
        };
        let node = &mut self.nodes[id.index()];
        node.kind = NodeKind::AstroExpression(AstroExpression { code, kind, spread });
        node.span = span(open, close + 1);
        Ok((id, close, spread))
    }

    /// Lexes JS from `open`, a `{` or a template literal's backtick, up to its closing delimiter, and returns where that is
    /// and whether a `,` is in no bracket there ([`AstroExpressionKind::Code`]); each chunk becomes a child of `expression`.
    fn js(&mut self, expression: NodeId, open: usize) -> PResult<(usize, bool)> {
        let template = self.bytes[open] == b'`';
        let unterminated = || error(DiagnosticKind::UnterminatedExpression, span(open, open + 1));
        let bytes = self.bytes;
        let mut stack: Vec<Open> = if template { vec![Open::Template] } else { vec![] };
        let mut top_level_comma = false;
        let mut operand = true;
        let mut last = Last::Other;
        let mut i = open + 1;
        loop {
            if stack.last() == Some(&Open::Template) {
                // A `\\` escapes the last byte, if any
                let Some(k) = bytes.get(i..).and_then(|rest| memchr3(b'`', b'\\', b'$', rest))
                else {
                    return unterminated();
                };
                i += k;
                match bytes[i] {
                    b'\\' => i += 2,
                    b'`' => {
                        stack.pop();
                        if template && stack.is_empty() {
                            return Ok((i, false));
                        }
                        operand = false;
                        i += 1;
                    }
                    _ if bytes.get(i + 1) == Some(&b'{') => {
                        stack.push(Open::Substitution);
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
            let mut now = Last::Other;
            match b {
                b'}' => {
                    operand = false;
                    let brace =
                        stack.iter().rposition(|it| matches!(it, Open::Brace | Open::Substitution));
                    let Some(at) = brace else { return Ok((i, top_level_comma)) };
                    stack.truncate(at);
                    i += 1;
                }
                b'{' => {
                    stack.push(Open::Brace);
                    operand = true;
                    i += 1;
                }
                b'\'' | b'"' => {
                    i += 1;
                    loop {
                        match bytes.get(i) {
                            // A line break ends it unclosed, which no expression parses
                            None | Some(b'\n' | b'\r') => return unterminated(),
                            // A line continuation's CRLF is one
                            Some(b'\\') if bytes[i + 1..].starts_with(b"\r\n") => i += 3,
                            Some(b'\\') => i += 2,
                            Some(&c) if c == b => break,
                            _ => i += 1,
                        }
                    }
                    i += 1;
                    operand = false;
                }
                b'`' => {
                    stack.push(Open::Template);
                    i += 1;
                }
                b'/' if operand && last != Last::Angle => {
                    let Some(end) = regex_end(bytes, i) else { return unterminated() };
                    i = end;
                    operand = false;
                }
                // A shift, JSX's `< p` aside (`1<<n`)
                b'<' if next == Some(b'<') => {
                    operand = true;
                    i += 2;
                }
                b'<' if operand && self.chunk_name(i).is_some() => {
                    i = self.chunk(expression, i, Chunk::Js)?;
                    operand = false;
                }
                b'(' | b'[' => {
                    stack.push(if b == b'(' && last == Last::Head {
                        Open::Head
                    } else {
                        Open::Group
                    });
                    operand = true;
                    i += 1;
                }
                b')' | b']' => {
                    operand = false;
                    // A statement's head (`if (a)`), which a statement follows
                    if matches!(stack.last(), Some(Open::Head | Open::Group)) {
                        operand = stack.pop() == Some(Open::Head);
                    }
                    i += 1;
                }
                b',' => {
                    top_level_comma |= stack.is_empty();
                    operand = true;
                    i += 1;
                }
                // TypeScript's non-null assertion (`a!`)
                b'!' if !operand && next != Some(b'=') => i += 1,
                b'+' | b'-' if next == Some(b) => {
                    // Postfix, more often than not
                    operand = false;
                    i += 2;
                }
                // A spread, which no property name follows
                b'.' if bytes[i..].starts_with(b"...") => {
                    operand = true;
                    i += 3;
                }
                b'.' | b'#' => {
                    now = Last::Name;
                    operand = true;
                    i += 1;
                }
                // Before identifiers, which take any other non-ASCII byte
                b if b.is_ascii_whitespace()
                    || b == 0x0B
                    || (b >= 0x80 && self.js_ws_len(i) > 0) =>
                {
                    now = last;
                    i = self.skip_js_ws(i);
                }
                b if is_js_identifier_part(b) => {
                    let start = i;
                    i = self.skip_js_word(i);
                    // A number's `.` and fraction (`1.`, `1.5`)
                    if b.is_ascii_digit()
                        && bytes.get(i) == Some(&b'.')
                        && bytes.get(i + 1) != Some(&b'.')
                    {
                        i = self.skip_js_word(i + 1);
                    }
                    let word = &bytes[start..i];
                    let name = last == Last::Name;
                    // `of` names a variable but after a binding in a `for`'s head (`for (x of`, not `for (of /`)
                    let of = word == b"of" && !operand && stack.last() == Some(&Open::Head);
                    operand = !name && (before_operand(word) || of);
                    now = match word {
                        _ if name => Last::Other,
                        b"if" | b"while" | b"for" | b"with" => Last::Head,
                        // `for await (`
                        b"await" if last == Last::Head => Last::Head,
                        _ => Last::Other,
                    };
                }
                // An arrow's `>` aside ([`Last::Angle`])
                b'>' if bytes[i - 1] != b'=' => {
                    now = Last::Angle;
                    operand = true;
                    i += 1;
                }
                _ => {
                    operand = true;
                    i += 1;
                }
            }
            last = now;
        }
    }

    /// Where the JS comment at `at` ends, the source's end for an unclosed `/*`; `None` for no comment.
    /// A `//` one ends at a JS line terminator: LF, CR, U+2028 or U+2029.
    pub(super) fn comment_end(&self, at: usize) -> Option<usize> {
        let len = self.bytes.len();
        match self.bytes.get(at..at + 2)? {
            b"//" => Some(
                memchr3_iter(b'\n', b'\r', 0xE2, &self.bytes[at + 2..])
                    .map(|k| at + 2 + k)
                    .find(|&p| {
                        self.bytes[p] != 0xE2
                            || matches!(self.bytes.get(p + 1..p + 3), Some([0x80, 0xA8 | 0xA9]))
                    })
                    .unwrap_or(len),
            ),
            b"/*" => Some(self.find(at + 2, len, b"*/").map_or(len, |end| end + 2)),
            _ => None,
        }
    }

    /// The length of the JS whitespace at `at`, 0 for none:
    /// ASCII whitespace, VT, BOM, the Unicode spaces and line separators, as Astro's compiler reads them between JSX's tokens and JS's.
    pub(super) fn js_ws_len(&self, at: usize) -> usize {
        match self.bytes.get(at..).unwrap_or_default() {
            [b, ..] if b.is_ascii_whitespace() || *b == 0x0B => 1,
            [0xC2, 0xA0, ..] => 2,
            [0xE1, 0x9A, 0x80, ..]
            | [0xE2, 0x80, 0x80..=0x8A | 0xA8 | 0xA9 | 0xAF, ..]
            | [0xE2, 0x81, 0x9F, ..]
            | [0xE3, 0x80, 0x80, ..]
            | [0xEF, 0xBB, 0xBF, ..] => 3,
            _ => 0,
        }
    }

    pub(super) fn skip_js_ws(&self, mut at: usize) -> usize {
        while let n @ 1.. = self.js_ws_len(at) {
            at += n;
        }
        at
    }

    /// Past the identifier's or number's bytes at `at`, up to JS whitespace (`for\u{a0}(` is `for`).
    fn skip_js_word(&self, mut at: usize) -> usize {
        while self
            .bytes
            .get(at)
            .is_some_and(|&b| is_js_identifier_part(b) && (b < 0x80 || self.js_ws_len(at) == 0))
        {
            at += 1;
        }
        at
    }

    /// Past the whitespace and JS comments at `at`.
    pub(super) fn skip_js_trivia(&self, mut at: usize) -> usize {
        loop {
            at = self.skip_js_ws(at);
            match self.comment_end(at) {
                Some(end) => at = end,
                None => return at,
            }
        }
    }

    /// Where the type arguments at `at` (`<`) end, past their `>`: angle brackets nested,
    /// outside strings, comments and `=>` (`<C<(a: T) => U>>`).
    /// A template literal type's `${}` holding a backtick ends it early, which no real file has been seen to hold.
    pub(super) fn type_arguments_end(&self, at: usize) -> Option<usize> {
        let bytes = self.bytes;
        let mut depth = 0u32;
        let mut i = at;
        while let Some(&b) = bytes.get(i) {
            match b {
                b'<' => depth += 1,
                b'>' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i + 1);
                    }
                }
                b'=' if bytes.get(i + 1) == Some(&b'>') => i += 1,
                b'\'' | b'"' | b'`' => loop {
                    i += 1;
                    match *bytes.get(i)? {
                        b'\\' => i += 1,
                        c if c == b => break,
                        _ => {}
                    }
                },
                b'/' if let Some(end) = self.comment_end(i) => {
                    i = end;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    /// Where the name starts when `<` at `at` starts markup where an operand goes: a name (one JS starts an identifier with,
    /// as its compiler reads it, `<日本>` too), a fragment, whitespace and JS comments before either (`< p>`, as JSX reads it),
    /// or a comment; not type parameters (`<T,>`, `<T extends U>`).
    fn chunk_name(&self, at: usize) -> Option<usize> {
        let bytes = self.bytes;
        if bytes.get(at) != Some(&b'<') {
            return None;
        }
        let name = self.skip_js_trivia(at + 1);
        let chunk = match *bytes.get(name)? {
            b if is_js_identifier_start(b) => {
                let after = self.skip_ws(self.skip(name, is_js_identifier_part));
                // `extends` an attribute's name where the tag ends or a value follows (`<C extends />`)
                !(bytes.get(after) == Some(&b',')
                    || (bytes[after..].starts_with(b"extends")
                        && bytes.get(after + 7).is_some_and(u8::is_ascii_whitespace)
                        && !matches!(bytes.get(self.skip_ws(after + 7)), Some(b'/' | b'>' | b'='))))
            }
            b'>' => true,
            b'!' => name == at + 1 && bytes[name..].starts_with(b"!--"),
            _ => false,
        };
        chunk.then_some(name)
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
                        if self.chunk_name(next).is_none() {
                            return Ok(self.pos);
                        }
                        self.push_text(self.pos, next);
                        self.pos = next;
                    }
                    // The `}`, the whitespace before it code
                    Chunk::Markup if self.byte(self.skip_ws(self.pos)) == Some(b'}') => {
                        return Ok(self.pos);
                    }
                    _ => {}
                }
                // A tag markup does not start but JSX does (`<日本>`, `< p>`)
                if let Some(name) = self.chunk_name(self.pos)
                    && !self.at_markup(self.pos)
                {
                    self.start_tag(name)?;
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

/// What is open in an expression's JS: a bracket, or a template literal's text or substitution.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    /// A statement's head's `(` (`if (`, `while (`, `for (`, `with (`): an operand follows its `)`.
    Head,
    /// Any other `(`, or a `[`.
    Group,
    /// A `{`, whose `}` no operand follows: a block's, which a regular expression may follow, is read as an object's
    /// (DIVERGENCES.md#what-the-js-lexer-cannot-tell).
    Brace,
    /// A template literal's text.
    Template,
    /// A template literal's `${`.
    Substitution,
}

/// What the last token tells about a word or a `(` after it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    /// `if`, `while`, `for`, `with` or `for await`: a `(` opens its head.
    Head,
    /// `.` or `#`: a property's name follows, no keyword (`a.if`, `#if`).
    Name,
    /// A `>` but an arrow's: a comparison's, which an operand follows (`a > <b/>`), or a type's closing one, which a division does (`x as A<B> / 2`).
    /// A `/` after it is a division: a regular expression it would misjudge runs past what ends the expression (AGENTS.md#scope).
    Angle,
    Other,
}

/// A keyword an operand follows: a `/` after one starts a regular expression, a `<` markup.
fn before_operand(word: &[u8]) -> bool {
    matches!(
        word,
        b"in"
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
