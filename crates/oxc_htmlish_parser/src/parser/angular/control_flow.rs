//! Angular's `@for`, `@if` and `@defer` parameters, split as its compiler reads them
//! (`parseForLoopParameters`, `parseConditionalBlockParameters`, `parsePrimaryTriggers`), and their expressions' readings (`expression.rs`).

use oxc_allocator::{Allocator, ArenaBox, ArenaVec};

use super::expression::{Kind, Lexer};
use crate::{
    ast::{
        AngularBlockKind, AngularBlockParameter, AngularBlockParameterKind, AngularDeferTrigger,
        AngularExpression, AngularLetVariable,
    },
    parser::{is_identifier_part, is_js_space, skip_js_space, trim_js},
    span::{Span, span},
};

/// The parameter at `index` of a `block`, `parameter` its trimmed span.
pub fn parameter<'a>(
    allocator: &'a Allocator,
    source: &str,
    block: AngularBlockKind,
    index: usize,
    parameter: Span,
) -> AngularBlockParameter<'a> {
    let s = parameter.slice(source);
    let base = parameter.start as usize;
    let at = |(start, end): (usize, usize)| span(base + start, base + end);
    let read =
        |expression: Span| super::expression::expression(allocator, source, expression, false);
    let kind = match (block, index) {
        (AngularBlockKind::For, 0) => {
            for_of(s).map(|(item, expression)| AngularBlockParameterKind::ForOf {
                item: at(item),
                expression: at(expression),
                angular: read(at(expression)),
            })
        }
        // `let` first, as Angular tries it
        (AngularBlockKind::For, _) => match after_keyword(s, "let") {
            Some(from) => let_variables(allocator, s, from, at).map(AngularBlockParameterKind::Let),
            None => after_keyword(s, "track").map(|from| {
                let expression = at(trim_js(s, (from, s.len())));
                AngularBlockParameterKind::Track { expression, angular: read(expression) }
            }),
        },
        (AngularBlockKind::If | AngularBlockKind::ElseIf, 1..) => after_keyword(s, "as")
            .map(|from| trim_js(s, (from, s.len())))
            .filter(|&(start, end)| is_identifier(&s[start..end]))
            .map(|alias| AngularBlockParameterKind::As { alias: at(alias) }),
        (AngularBlockKind::Defer, _) => defer(allocator, source, s, at, &read),
        _ => None,
    };
    let kind = kind.unwrap_or_else(|| {
        let expression = index == 0
            && matches!(
                block,
                AngularBlockKind::If
                    | AngularBlockKind::ElseIf
                    | AngularBlockKind::Switch
                    | AngularBlockKind::Case
            );
        AngularBlockParameterKind::Plain(if expression { read(parameter) } else { None })
    });
    AngularBlockParameter { span: parameter, kind }
}

/// `@defer`'s `when` and `on`, by the patterns `parsePrimaryTriggers` tries:
/// `/^when\s/` and `/^on\s/`, after `/^prefetch\s+/` or `/^hydrate\s+/` too.
/// Not read yet, so [`Plain`](AngularBlockParameterKind::Plain): `@defer`'s `hydrate never` and `name x`,
/// and the `when` and `let` of `@boundary`'s `@error` (`createBoundaryBlock`), whose `when` is an expression too.
fn defer<'a>(
    allocator: &'a Allocator,
    source: &str,
    s: &str,
    at: impl Fn((usize, usize)) -> Span,
    read: &impl Fn(Span) -> Option<ArenaBox<'a, AngularExpression<'a>>>,
) -> Option<AngularBlockParameterKind<'a>> {
    let (prefix, from) = ["prefetch", "hydrate"]
        .into_iter()
        .find_map(|word| Some((Some(at((0, word.len()))), after_keyword(s, word)?)))
        .unwrap_or((None, 0));
    let rest = &s[from..];
    if let Some(after) = after_keyword(rest, "when") {
        let expression = at(trim_js(s, (from + after, s.len())));
        let keyword = at((from, from + "when".len()));
        return Some(AngularBlockParameterKind::When {
            prefix,
            keyword,
            expression,
            angular: read(expression),
        });
    }
    let after = from + after_keyword(rest, "on")?;
    let triggers = triggers(allocator, source, at((after, s.len())), read)?;
    Some(AngularBlockParameterKind::On { prefix, keyword: at((from, from + "on".len())), triggers })
}

/// `on`'s triggers in `at`, split as `OnTriggerParser` splits them; `None` where it reports a token.
fn triggers<'a>(
    allocator: &'a Allocator,
    source: &str,
    at: Span,
    read: &impl Fn(Span) -> Option<ArenaBox<'a, AngularExpression<'a>>>,
) -> Option<ArenaVec<'a, AngularDeferTrigger<'a>>> {
    let mut tokens = vec![];
    Lexer::new(at.slice(source), false).scan(&mut tokens, false)?;
    let base = at.start as usize;
    let range =
        |first: usize, last: usize| span(base + tokens[first].start, base + tokens[last].end);
    let mut out = ArenaVec::new_in(&allocator);
    let mut i = 0;
    while i < tokens.len() {
        if tokens[i].kind != Kind::Identifier {
            return None;
        }
        let name = range(i, i);
        let parameters = match tokens.get(i + 1) {
            Some(next) if next.is_char(b'(') => {
                // Up to the `)` outside a `()`, `[]` or `{}`, split at the commas outside them;
                // a parameter starts at `start`, and holds a comma that would leave it empty
                let mut parameters = ArenaVec::new_in(&allocator);
                let mut closers = vec![];
                let mut start = i + 2;
                let mut j = start;
                loop {
                    let token = tokens.get(j)?;
                    if token.is_char(b')') && closers.is_empty() {
                        if j > start {
                            parameters.push(range(start, j - 1));
                        }
                        break;
                    }
                    match token.kind {
                        Kind::Character(b'(') => closers.push(b')'),
                        Kind::Character(b'[') => closers.push(b']'),
                        Kind::Character(b'{') => closers.push(b'}'),
                        _ => {}
                    }
                    if closers.last().is_some_and(|&c| token.is_char(c)) {
                        closers.pop();
                    }
                    if j > start && closers.is_empty() && token.is_char(b',') {
                        parameters.push(range(start, j - 1));
                        start = j + 1;
                    }
                    j += 1;
                }
                // Past the `)`: another trigger or the end
                if tokens.get(j + 1).is_some_and(|t| !t.is_char(b',')) {
                    return None;
                }
                i = j;
                Some(parameters)
            }
            Some(next) if !next.is_char(b',') => return None,
            _ => None,
        };
        let options = parameters
            .as_ref()
            .and_then(|parameters| parameters.first())
            .filter(|first| {
                name.slice(source) == "viewport" && first.slice(source).starts_with('{')
            })
            .and_then(|&first| read(first));
        out.push(AngularDeferTrigger { name, parameters, options });
        // Past the name or the `)`, and the `,`
        i += 2;
    }
    Some(out)
}

/// `/^word\s+/` at the start of `s`: where the rest starts.
fn after_keyword(s: &str, word: &str) -> Option<usize> {
    let rest = s.strip_prefix(word)?;
    let from = s.len() - rest.len();
    let after = skip_js_space(s, from);
    (after > from).then_some(after)
}

/// `/^\s*([0-9A-Za-z_$]*)\s+of\s+([\S\s]*)/` inside the parentheses Angular strips (`stripOptionalParentheses`):
/// the item and the expression; `None` without an item.
fn for_of(s: &str) -> Option<((usize, usize), (usize, usize))> {
    let (start, end) = strip_parentheses(s)?;
    let t = &s[..end];
    let item_start = skip_js_space(t, start);
    let item_end =
        item_start + t[item_start..].bytes().take_while(|&b| is_identifier_part(b)).count();
    let of = skip_js_space(t, item_end);
    if item_end == item_start || of == item_end {
        return None;
    }
    let expression = trim_js(t, (of + after_keyword(&t[of..], "of")?, t.len()));
    (expression.0 < expression.1).then_some(((item_start, item_end), expression))
}

/// The parentheses before and after `s`'s content, past whitespace, as many on each side: `(start, end)` inside them.
fn strip_parentheses(s: &str) -> Option<(usize, usize)> {
    let mut open = 0;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' => {
                start = i + 1;
                open += 1;
            }
            c if is_js_space(c) => {}
            _ => break,
        }
    }
    let mut end = s.len();
    for (i, c) in s.char_indices().rev() {
        if open == 0 {
            break;
        }
        match c {
            ')' => {
                end = i;
                open -= 1;
            }
            c if is_js_space(c) => {}
            _ => break,
        }
    }
    (open == 0 && start <= end).then_some((start, end))
}

/// `name = variable, …` from `from`: split at `,`, then at `=`, each part trimmed.
fn let_variables<'a>(
    allocator: &'a Allocator,
    s: &str,
    from: usize,
    at: impl Fn((usize, usize)) -> Span,
) -> Option<ArenaVec<'a, AngularLetVariable>> {
    let mut variables = ArenaVec::new_in(&allocator);
    let mut part_start = from;
    for part in s[from..].split(',') {
        let mut halves = part.splitn(3, '=');
        let (Some(name), Some(value), None) = (halves.next(), halves.next(), halves.next()) else {
            return None;
        };
        let name = trim_js(s, (part_start, part_start + name.len()));
        let value_start = part_start + part.len() - value.len();
        let value = trim_js(s, (value_start, value_start + value.len()));
        if !is_identifier(&s[name.0..name.1]) || value.0 == value.1 {
            return None;
        }
        variables.push(AngularLetVariable { name: at(name), value: at(value) });
        part_start += part.len() + 1;
    }
    Some(variables)
}

/// `/^[$A-Z_][0-9A-Z_$]*$/i`.
fn is_identifier(s: &str) -> bool {
    s.bytes().next().is_some_and(|b| !b.is_ascii_digit()) && s.bytes().all(is_identifier_part)
}
