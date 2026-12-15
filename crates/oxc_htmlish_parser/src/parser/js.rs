//! The JS lexer that ends an expression where JS's grammar would, without parsing it (Astro's, Svelte's).
//!
//! Strings, template literals, comments, regular expressions and brackets, and whether an operand comes next,
//! which tells a regular expression from a division (and in Astro markup from a comparison), as the compilers' parsers tell them;
//! a `)` closing a statement's head is followed by one ([`Open::Head`]).
//! What it sees in no bracket ([`Lexed`]) is where Svelte's tags split their parts (`{#each xs as x}`).
//!
//! NOTE: The lexer approximates what a parser decides from its grammar (whether an operand comes next, type arguments),
//! and the differential keeps the two in step (`astro/mod.rs` names the API that would share them).
//!
//! Pure functions over the source's bytes, for any host that holds JS in braces (markup reaches the host through [`lex`]'s hook).

use memchr::{memchr3, memchr3_iter, memmem};

/// What the lexer saw of the code in no bracket and no template literal, and where it ends.
#[derive(Clone, Copy, Debug, Default)]
pub struct Lexed {
    /// The `}` (or a template literal value's closing backtick) that ends the code.
    pub end: usize,
    /// Where its last token ends: before the whitespace and comments up to `end`.
    pub code_end: usize,
    /// The first `,`.
    pub comma: Option<usize>,
    /// The first `;`.
    pub semicolon: Option<usize>,
    /// The last `as` after an operand, no property's name (`a.as`) nor a variable's (`a / as`).
    pub last_as: Option<usize>,
    /// The first `then` or `catch` after an operand, no property's name (`a.then`) nor a variable's (`c ? then : d`).
    pub then_catch: Option<usize>,
}

/// Lexes JS from `from` up to the `}` that closes it (the closing backtick of a template literal it is in, with `template`),
/// and returns where that is, with what it saw in no bracket ([`Lexed`]); `Ok(None)` where the bytes end first, or a string or
/// a regular expression does not close on its line.
/// `split`: track Svelte's split words (`as`, `then`, `catch`).
/// `markup`: at a `<` where an operand goes, the host's markup up to where it returns, or `Ok(None)` for none (`a < b`).
pub fn lex<E>(
    bytes: &[u8],
    from: usize,
    template: bool,
    split: bool,
    mut markup: impl FnMut(usize) -> Result<Option<usize>, E>,
) -> Result<Option<Lexed>, E> {
    let mut stack: Vec<Open> = if template { vec![Open::Template] } else { vec![] };
    let mut lexed = Lexed::default();
    let mut operand = true;
    let mut last = Last::Other;
    let mut i = from;
    loop {
        if stack.last() == Some(&Open::Template) {
            // A `\\` escapes the last byte, if any
            let Some(k) = bytes.get(i..).and_then(|rest| memchr3(b'`', b'\\', b'$', rest)) else {
                return Ok(None);
            };
            i += k;
            match bytes[i] {
                b'\\' => i += 2,
                b'`' => {
                    stack.pop();
                    if template && stack.is_empty() {
                        lexed.end = i;
                        return Ok(Some(lexed));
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
            lexed.code_end = i;
            continue;
        }
        let Some(&b) = bytes.get(i) else { return Ok(None) };
        if b == b'/'
            && let Some(end) = comment_end(bytes, i)
        {
            i = end;
            continue;
        }
        let next = bytes.get(i + 1).copied();
        let top = stack.is_empty();
        // After an operand, a type's `>` too ([`Last::Angle`]): a `/` is a division, a split word one
        let after_operand = !operand || last == Last::Angle;
        let mut now = Last::Other;
        match b {
            b'}' => {
                operand = false;
                let brace =
                    stack.iter().rposition(|it| matches!(it, Open::Brace | Open::Substitution));
                let Some(at) = brace else {
                    lexed.end = i;
                    return Ok(Some(lexed));
                };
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
                        None | Some(b'\n' | b'\r') => return Ok(None),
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
            b'/' if !after_operand => {
                let Some(end) = regex_end(bytes, i) else { return Ok(None) };
                i = end;
                operand = false;
            }
            // A shift, JSX's `< p` aside (`1<<n`)
            b'<' if next == Some(b'<') => {
                operand = true;
                i += 2;
            }
            b'<' if operand && let Some(end) = markup(i)? => {
                i = end;
                operand = false;
            }
            b'(' | b'[' => {
                stack.push(if b == b'(' && last == Last::Head { Open::Head } else { Open::Group });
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
                if top {
                    lexed.comma.get_or_insert(i);
                }
                operand = true;
                i += 1;
            }
            b';' => {
                if top {
                    lexed.semicolon.get_or_insert(i);
                }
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
            b if b.is_ascii_whitespace() || b == 0x0B || (b >= 0x80 && ws_len(bytes, i) > 0) => {
                // `last` stays, and no token ends
                i = skip_ws(bytes, i);
                continue;
            }
            b if is_identifier_part(b) => {
                let start = i;
                i = skip_word(bytes, i);
                // A number's `.` and fraction (`1.`, `1.5`)
                if b.is_ascii_digit()
                    && bytes.get(i) == Some(&b'.')
                    && bytes.get(i + 1) != Some(&b'.')
                {
                    i = skip_word(bytes, i + 1);
                }
                let word = &bytes[start..i];
                let name = last == Last::Name;
                // Svelte's split words, after an operand (one where an operand goes names a variable: `a / as`, `c ? then : d`),
                // an operand after them (a pattern, a type); Astro reads none
                let split_word = split
                    && top
                    && !name
                    && after_operand
                    && match word {
                        b"as" => {
                            lexed.last_as = Some(start);
                            true
                        }
                        b"then" | b"catch" if lexed.then_catch.is_none() => {
                            lexed.then_catch = Some(start);
                            true
                        }
                        _ => false,
                    };
                // `of` names a variable but after a binding in a `for`'s head (`for (x of`, not `for (of /`)
                let of = word == b"of" && !operand && stack.last() == Some(&Open::Head);
                operand = !name && (before_operand(word) || of || split_word);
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
        lexed.code_end = i;
    }
}

/// Where the JS comment at `at` ends, the bytes' end for an unclosed `/*`; `None` for no comment.
/// A `//` one ends at a JS line terminator: LF, CR, U+2028 or U+2029.
pub fn comment_end(bytes: &[u8], at: usize) -> Option<usize> {
    let len = bytes.len();
    match bytes.get(at..at + 2)? {
        b"//" => Some(
            memchr3_iter(b'\n', b'\r', 0xE2, &bytes[at + 2..])
                .map(|k| at + 2 + k)
                .find(|&p| {
                    bytes[p] != 0xE2 || matches!(bytes.get(p + 1..p + 3), Some([0x80, 0xA8 | 0xA9]))
                })
                .unwrap_or(len),
        ),
        b"/*" => Some(memmem::find(&bytes[at + 2..], b"*/").map_or(len, |end| at + 2 + end + 2)),
        _ => None,
    }
}

/// The length of the JS whitespace at `at`, 0 for none:
/// ASCII whitespace, VT, BOM, the Unicode spaces and line separators,
/// as Astro's compiler reads them between JSX's tokens and JS's, and Svelte's between its own (its `is_whitespace`).
pub fn ws_len(bytes: &[u8], at: usize) -> usize {
    match bytes.get(at..).unwrap_or_default() {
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

/// Past the JS whitespace at `at`.
pub fn skip_ws(bytes: &[u8], mut at: usize) -> usize {
    while let n @ 1.. = ws_len(bytes, at) {
        at += n;
    }
    at
}

/// Past the identifier's or number's bytes at `at`, up to JS whitespace (`for\u{a0}(` is `for`).
pub fn skip_word(bytes: &[u8], mut at: usize) -> usize {
    while bytes
        .get(at)
        .is_some_and(|&b| is_identifier_part(b) && (b < 0x80 || ws_len(bytes, at) == 0))
    {
        at += 1;
    }
    at
}

/// Past the whitespace and JS comments at `at`.
pub fn skip_trivia(bytes: &[u8], mut at: usize) -> usize {
    loop {
        at = skip_ws(bytes, at);
        match comment_end(bytes, at) {
            Some(end) => at = end,
            None => return at,
        }
    }
}

/// A byte JS starts an identifier with, a non-ASCII one's included.
pub fn is_identifier_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || matches!(b, b'_' | b'$') || b >= 0x80
}

/// A byte of a JS identifier (or a number), a non-ASCII one's included.
pub fn is_identifier_part(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$') || b >= 0x80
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
    while bytes.get(i).is_some_and(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$')) {
        i += 1;
    }
    Some(i)
}
