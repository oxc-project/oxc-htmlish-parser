//! Astro's frontmatter, text and expressions; its tags in `tag.rs`.
//!
//! - The frontmatter, found as its compiler finds it (`scan_astro_frontmatter` of withastro/oxc's `astro/parse.rs`):
//!   the first `---` before any `<`, `{` or `}` opens it, wherever it is on its line,
//!   and the first `---` outside a string, a template literal, a comment and a regular expression closes it.
//! - An expression's end, and its markup chunks, found by the JS lexer (`js.rs`),
//!   which tells markup from a comparison as its compiler's parser tells them.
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

use memchr::{memchr, memchr3};

use super::*;

mod tag;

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
    /// The nodes up to the end: the frontmatter first in the document, then text and markup.
    pub(super) fn astro_children(&mut self) -> PResult<()> {
        if self.base_parent == NodeId::DOCUMENT {
            self.frontmatter();
        }
        while self.pos < self.bytes.len() {
            // The text stops at markup, or at the end
            if !self.astro_at_markup(self.pos) {
                self.astro_text(self.bytes.len())?;
                if self.pos == self.bytes.len() {
                    break;
                }
            }
            self.astro_markup()?;
        }
        Ok(())
    }

    /// Text from `pos` up to `limit` or the next markup, split at expressions.
    /// Braces are text under a `math`, where its compiler reads them as text, and right after one's end tag, up to a `<`;
    /// in an expression's markup, a `}` ends the text.
    fn astro_text(&mut self, limit: usize) -> PResult<()> {
        let braces_from = if self.context().math {
            limit
        } else if self.after_math_end() {
            memchr(b'<', &self.bytes[self.pos..limit]).map_or(limit, |i| self.pos + i)
        } else {
            self.pos
        };
        let mut start = self.pos;
        while self.pos < limit {
            let Some(i) = memchr3(b'<', b'{', b'}', &self.bytes[self.pos..limit]) else {
                self.pos = limit;
                break;
            };
            self.pos += i;
            match self.bytes[self.pos] {
                b'<' => {
                    if self.astro_at_markup(self.pos) {
                        break;
                    }
                    self.pos += 1;
                }
                _ if self.pos < braces_from => self.pos += 1,
                b'{' => {
                    self.push_text(start, self.pos);
                    let (_, close, _) = self.expression(self.pos, Place::Child)?;
                    self.pos = close + 1;
                    start = self.pos;
                    // A chunk's own child: its end is the chunk's to tell (the whitespace before a `}` is code)
                    if matches!(self.nodes[self.parent().index()].kind, NodeKind::AstroChunk) {
                        break;
                    }
                }
                // In an expression's markup, the caller's to read: the expression's end, or an error;
                // text elsewhere (DIVERGENCES.md#a-brace-no-expression-takes)
                _ => {
                    if matches!(self.nodes[self.base_parent.index()].kind, NodeKind::AstroChunk) {
                        break;
                    }
                    self.pos += 1;
                }
            }
        }
        self.push_text(start, self.pos);
        Ok(())
    }

    /// The last node before `pos` is a `math` element's end tag.
    fn after_math_end(&self) -> bool {
        self.nodes[self.parent().index()].last_child.is_some_and(|last| {
            let node = &self.nodes[last.index()];
            node.span.end as usize == self.pos
                && matches!(&node.kind, NodeKind::Element(el)
                    if el.key == "math" && el.end_tag.is_some() && el.content == Content::Normal)
        })
    }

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
            let lexed = self.js(open + 1, open, Some(id))?;
            (lexed.end, lexed.comma.is_some())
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
    pub(super) fn chunk_name(&self, at: usize) -> Option<usize> {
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
    pub(super) fn chunk(&mut self, expression: NodeId, start: usize, end: Chunk) -> PResult<usize> {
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
                    && !self.astro_at_markup(self.pos)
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
                _ if self.astro_at_markup(self.pos) => self.astro_markup()?,
                _ => self.astro_text(self.bytes.len())?,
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
