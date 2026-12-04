//! Astro's frontmatter, found as its compiler finds it (`scan_astro_frontmatter` of withastro/oxc's `astro/parse.rs`):
//! the first `---` before any `<`, `{` or `}` opens it, wherever it is on its line,
//! and the first `---` outside a string, a template literal, a comment and a regular expression closes it.

use super::*;

impl Builder<'_> {
    /// The frontmatter as the first node, after the text before its opening fence, if any.
    pub(super) fn frontmatter(&mut self) {
        let Some((open, close)) = fences(self.bytes) else { return };
        self.push_text(0, open);
        let code = span(open + 3, close);
        self.push(NodeKind::AstroFrontmatter(AstroFrontmatter { code }), span(open, close + 3));
        self.pos = close + 3;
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
