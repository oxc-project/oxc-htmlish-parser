//! `sig-batch <html|vue|angular|astro>`: reads a JSON array of sources on stdin, prints a JSON array with,
//! per source, its structural signature, the error message as a string,
//! or `"invariant: …"` when the AST breaks one (`tests/check`).
//! The subprocess bridge for `tasks/differential/run.ts`, which builds the same shape from the oracle.
//!
//! - element: `["el", name, flags, attrs, children]`, the name with Astro's type arguments (`C<T>`), flags from `/` (written `/>`), `e` (end tag), `lf` (ignored first line break)
//! - attribute: `[name, value | null]`, plus `dir, arg | null, dynamic, modifiers, for` for a Vue directive,
//!   `for` being `[value, key, index, source]` (each `null` when missing) or `null`;
//!   `["comment", raw]` for a start-tag comment; an Angular value's `{{ }}` expressions follow it when it has any,
//!   and a `*x` value's `["tb", bindings | null]`, each `["e", key, expression]`, `["l", name, value]` or `["a", key, alias]`
//! - `["t" | "i" | "d" | "x", raw]`: text, interpolation, doctype, CDATA
//! - `["c", content]`: comment, without its delimiters; `["bc", content, opening]` a bogus one (`<!x>`, `<?x>`, `</ x>`)
//! - `["b", name, parameters, children, reading]`: Angular block, `name` its kind's (as written when unknown),
//!   `reading` its parameters' split
//!   (`[item, expression, track, [[name, value], …], alias]`, each `null` when none,
//!   then the expressions' readings, and `@defer`'s triggers in source order, each `[prefix, name, reading, argument]`)
//! - `["l", name, value]`: Angular `@let`
//! - `["icu", expression, type, cases]`, `["case", value, children]`: Angular ICU expression
//! - `["fm", code]`: Astro's frontmatter, between its fences
//! - `["{", code, chunks]`: an Astro expression, each chunk a `\0` in `code` and its nodes in `chunks`;
//!   an attribute's is its value, the name `null` for one without (`{a}`, `{...a}`)
//! - `["st", kind, raw]`: a Svelte tag, `{@const}`'s with its pattern and value;
//!   `["sb", kind, raw, branches]`: a Svelte block, each branch `["br", kind, raw, parts, children]`;
//!   a Svelte attribute `[name, value, codes]` (`value` with its braces for `a={b}`), or `[kind, code]` in braces (`{}`, `...`, `@attach`)

#[path = "../../../crates/oxc_htmlish_parser/tests/check/mod.rs"]
mod check;

use oxc_htmlish_parser::{
    Allocator, Dialect, Parser,
    ast::{
        AngularAttribute, AngularBlock, AngularBlockParameterKind, AngularCode, AngularExpression,
        AngularTemplateBinding, AttributeKind, Element, ElementKind, Interpolation, NodeId,
        NodeKind, Quote, Root, SvelteBracedKind, SvelteBranchKind, SvelteTagKind,
    },
};
use serde_json::{Value, json};

/// The dialect: Angular's `{{ }}` carries its reading, a Svelte element whether it is a component, a root block (the `module` script),
/// or a root-only meta element.
static DIALECT: std::sync::OnceLock<Dialect> = std::sync::OnceLock::new();

fn main() {
    let dialect = match std::env::args().nth(1).as_deref() {
        Some("html") => Dialect::Html,
        Some("vue") => Dialect::Vue,
        Some("angular") => Dialect::Angular,
        Some("astro") => Dialect::Astro,
        Some("svelte") => Dialect::Svelte,
        other => panic!("unknown dialect {other:?}, expected html, vue, angular, astro or svelte"),
    };
    DIALECT.set(dialect).unwrap();
    let buf = std::io::read_to_string(std::io::stdin()).unwrap();
    let inputs: Vec<String> = serde_json::from_str(&buf).expect("JSON array of strings");
    let mut allocator = Allocator::default();
    let outputs: Vec<Value> = inputs
        .iter()
        .map(|source| {
            let sig = match Parser::new(&allocator, source, dialect).parse() {
                Ok(root) => match check::check(&root, NodeId::DOCUMENT) {
                    Ok(()) => children(source, &root, NodeId::DOCUMENT),
                    Err(broken) => Value::String(format!("invariant: {broken}")),
                },
                Err(diagnostic) => Value::String(diagnostic.to_string()),
            };
            allocator.reset();
            sig
        })
        .collect();
    serde_json::to_writer(std::io::stdout().lock(), &outputs).unwrap();
}

fn children(source: &str, root: &Root<'_>, id: NodeId) -> Value {
    root.children(id).map(|(child, _)| node(source, root, child)).collect()
}

fn node(source: &str, root: &Root<'_>, id: NodeId) -> Value {
    let node = &root[id];
    let raw = |kind: &str| json!([kind, node.span.slice(source)]);
    match &node.kind {
        NodeKind::Document => unreachable!(),
        NodeKind::Element(el) => element(source, root, id, el),
        NodeKind::Text(_) => raw("t"),
        // Angular's reading of it, `null` where it reports an error
        NodeKind::Interpolation(n) if DIALECT.get() == Some(&Dialect::Angular) => {
            json!([
                "i",
                node.span.slice(source),
                Interpolation::decodes_quote(
                    Interpolation::expression(node.span).slice(source),
                    Dialect::Angular
                ),
                n.angular.as_deref().map(|e| expression(source, e))
            ])
        }
        NodeKind::Interpolation(_) => json!([
            "i",
            node.span.slice(source),
            Interpolation::decodes_quote(
                Interpolation::expression(node.span).slice(source),
                Dialect::Vue
            )
        ]),
        // A bogus comment keeps how it opened (`<!`, `<?`, `</`): Vue drops some kinds only.
        NodeKind::Comment(n) if n.bogus => {
            json!(["bc", n.content.slice(source), &node.span.slice(source)[..2]])
        }
        NodeKind::Comment(n) => json!(["c", n.content.slice(source)]),
        NodeKind::ConditionalComment(_)
        | NodeKind::ConditionalStart(_)
        | NodeKind::ConditionalEnd => {
            let raw = node.span.slice(source);
            json!(["c", &raw[4..raw.len() - 3]])
        }
        NodeKind::DocType(_) => raw("d"),
        NodeKind::Cdata => raw("x"),
        // Never compared: the oracles report it
        NodeKind::EndTag(_) => raw("e"),
        NodeKind::AngularBlock(b) => {
            let parameters: Vec<&str> = b.parameters.iter().map(|p| p.span.slice(source)).collect();
            // As Angular names it (`AngularBlock::kind`), or as written
            let name = b.kind.name().unwrap_or_else(|| b.name.slice(source));
            json!([
                "b",
                name,
                parameters,
                children(source, root, id),
                block_reading(source, b),
                b.connected
            ])
        }
        NodeKind::AngularLetDeclaration(n) => json!([
            "l",
            n.name.slice(source),
            n.value.slice(source),
            n.angular.as_deref().map(|e| expression(source, e))
        ]),
        NodeKind::AngularIcu(n) => json!([
            "icu",
            n.expression.slice(source),
            n.type_name.slice(source),
            children(source, root, id)
        ]),
        NodeKind::AngularIcuCase(n) => {
            json!(["case", n.value.slice(source), children(source, root, id)])
        }
        NodeKind::AstroFrontmatter(n) => json!(["fm", n.code.slice(source)]),
        NodeKind::AstroExpression(_) => astro_expression(source, root, id),
        NodeKind::AstroChunk => unreachable!("in an expression"),
        NodeKind::SvelteTag(tag) => {
            let raw = node.span.slice(source);
            match tag.kind {
                SvelteTagKind::Const { pattern, value } => {
                    json!(["st", "const", raw, pattern.slice(source), value.slice(source)])
                }
                kind => {
                    let kind = match kind {
                        SvelteTagKind::Expression => "{",
                        SvelteTagKind::Html => "html",
                        SvelteTagKind::Render => "render",
                        SvelteTagKind::Debug => "debug",
                        _ => "decl",
                    };
                    json!(["st", kind, raw])
                }
            }
        }
        NodeKind::SvelteBlock(b) => {
            json!(["sb", b.kind.name(), node.span.slice(source), children(source, root, id)])
        }
        NodeKind::SvelteBranch(b) => {
            let s = |span: oxc_htmlish_parser::Span| span.slice(source);
            let o = |span: Option<oxc_htmlish_parser::Span>| span.map(|span| span.slice(source));
            let (kind, parts) = match b.kind {
                SvelteBranchKind::If { test } => ("if", json!([s(test)])),
                SvelteBranchKind::ElseIf { test } => ("elseif", json!([s(test)])),
                SvelteBranchKind::Else => ("else", json!([])),
                SvelteBranchKind::Each(e) => {
                    ("each", json!([s(e.expression), o(e.pattern), o(e.index), o(e.key)]))
                }
                SvelteBranchKind::Await { expression, branch } => (
                    "await",
                    json!([
                        s(expression),
                        branch.map(|b| if b.catch { "catch" } else { "then" }),
                        o(branch.and_then(|b| b.pattern))
                    ]),
                ),
                SvelteBranchKind::Then { pattern } => ("then", json!([o(pattern)])),
                SvelteBranchKind::Catch { pattern } => ("catch", json!([o(pattern)])),
                SvelteBranchKind::Key { expression } => ("key", json!([s(expression)])),
                SvelteBranchKind::Snippet { name, type_parameters, .. } => {
                    ("snippet", json!([s(name), o(type_parameters)]))
                }
            };
            json!(["br", kind, node.span.slice(source), parts, children(source, root, id)])
        }
    }
}

fn astro_expression(source: &str, root: &Root<'_>, id: NodeId) -> Value {
    let NodeKind::AstroExpression(e) = root[id].kind else { unreachable!() };
    // A spread's code is its argument: the compiler's is all between the braces
    let start = if e.spread { root[id].span.start + 1 } else { e.code.start };
    let (mut code, mut at) = (String::new(), start);
    let mut chunks = vec![];
    for (chunk, node) in root.children(id) {
        code.push_str(&source[at as usize..node.span.start as usize]);
        code.push('\0');
        at = node.span.end;
        chunks.push(children(source, root, chunk));
    }
    code.push_str(&source[at as usize..e.code.end as usize]);
    json!(["{", code, chunks])
}

/// `[item, expression, track, [[name, value], …], alias]` from a block's parameters, each `null` when none.
fn block_reading(source: &str, block: &AngularBlock<'_>) -> Value {
    let (mut item, mut expression, mut track, mut lets, mut alias) =
        (None, None, None, vec![], None);
    // Angular's readings of the expressions: the block's own (`@if`'s, `@for`'s `of`, `@switch`'s, `@case`'s), and `track`'s
    let (mut own, mut track_reading) = (None, None);
    let reading = |e: &Option<_>| e.as_deref().map(|e| self::expression(source, e));
    // `@defer`'s triggers, in source order: `[prefix, name, reading, argument]`,
    // `reading` a `when`'s expression's or `viewport`'s options', `argument` a `timer`'s delay or a trigger's reference
    let mut triggers = vec![];
    let prefix = |prefix: &Option<oxc_htmlish_parser::Span>| prefix.map_or("", |p| p.slice(source));
    for parameter in &block.parameters {
        match &parameter.kind {
            AngularBlockParameterKind::Plain(e) => own = own.or_else(|| reading(e)),
            AngularBlockParameterKind::ForOf { item: i, expression: e, angular } => {
                (item, expression) = (Some(i.slice(source)), Some(e.slice(source)));
                own = own.or_else(|| reading(angular));
            }
            AngularBlockParameterKind::Track { expression: e, angular } => {
                track = Some(e.slice(source));
                track_reading = track_reading.or_else(|| reading(angular));
            }
            AngularBlockParameterKind::Let(variables) => lets.extend(
                variables.iter().map(|v| json!([v.name.slice(source), v.value.slice(source)])),
            ),
            AngularBlockParameterKind::As { alias: a } => alias = Some(a.slice(source)),
            AngularBlockParameterKind::When { prefix: p, angular, .. } => {
                triggers.push(json!([prefix(p), "when", reading(angular), null]));
            }
            AngularBlockParameterKind::On { prefix: p, triggers: on, .. } => {
                triggers.extend(on.iter().map(|trigger| {
                    let name = trigger.name.slice(source);
                    let first = trigger.parameters.iter().flatten().next().map(|p| p.slice(source));
                    let argument = match name {
                        "timer" => json!(first.and_then(delay)),
                        "hover" | "interaction" | "viewport" if trigger.options.is_none() => {
                            json!(first)
                        }
                        _ => Value::Null,
                    };
                    json!([prefix(p), name, reading(&trigger.options), argument])
                }));
            }
        }
    }
    json!([item, expression, track, lets, alias, [own, track_reading], triggers])
}

/// A `timer`'s delay in ms, as `parseDeferredTime` reads it (`/^\d+\.?\d*(ms|s)?$/`).
fn delay(time: &str) -> Option<f64> {
    let (number, scale) = match time.strip_suffix("ms") {
        Some(number) => (number, 1.0),
        None => time.strip_suffix('s').map_or((time, 1.0), |number| (number, 1000.0)),
    };
    let (int, fraction) = number.split_once('.').unwrap_or((number, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if int.is_empty() || !digits(int) || !digits(fraction) {
        return None;
    }
    number.parse::<f64>().ok().map(|n| n * scale)
}

/// `[code, [[name, [argument, …]], …], comment]`, each piece of code `[text, nested]` ([`code()`])
fn expression(source: &str, e: &AngularExpression<'_>) -> Value {
    let pipes: Vec<Value> = e
        .pipes
        .iter()
        .map(|p| {
            let arguments: Vec<Value> = p.arguments.iter().map(|a| code(source, a)).collect();
            json!([p.name.slice(source), arguments])
        })
        .collect();
    json!([code(source, &e.code), pipes, e.comment.map(|c| c.slice(source))])
}

/// `[text, [[text, in_parens, expression], …]]`, the last its nested pipes
fn code(source: &str, code: &AngularCode) -> Value {
    let nested: Vec<Value> = code
        .nested
        .iter()
        .map(|n| json!([n.span.slice(source), n.parens, expression(source, &n.expression)]))
        .collect();
    json!([code.span.slice(source), nested])
}

fn template_bindings(source: &str, bindings: &[AngularTemplateBinding]) -> Value {
    let s = |span: Option<oxc_htmlish_parser::Span>| span.map(|span| span.slice(source));
    // Flat as Angular's: an expression's alias one of its own, of the expression's key
    bindings
        .iter()
        .flat_map(|binding| match binding {
            AngularTemplateBinding::Expression { key, expression, angular, alias } => {
                let reading = angular.as_deref().map(|e| self::expression(source, e));
                let mut out = vec![json!(["e", s(*key), s(*expression), reading])];
                out.extend(alias.map(|alias| json!(["a", s(*key), s(Some(alias))])));
                out
            }
            AngularTemplateBinding::Let { name, value } => {
                vec![json!(["l", s(Some(*name)), s(*value)])]
            }
            AngularTemplateBinding::As { key, alias } => {
                vec![json!(["a", s(Some(*key)), s(Some(*alias))])]
            }
        })
        .collect()
}

fn element(source: &str, root: &Root<'_>, id: NodeId, el: &Element<'_>) -> Value {
    let mut flags = String::new();
    if el.self_closing {
        flags.push('/');
    }
    if el.end_tag.is_some() {
        flags.push('e');
    }
    if el.leading_lf {
        flags.push_str("lf");
    }
    // Svelte's compiler's node type (`Component`, `Script` and its `context`, `SvelteHead`, …)
    if DIALECT.get() == Some(&Dialect::Svelte) {
        match el.kind {
            ElementKind::Component => flags.push('c'),
            ElementKind::RootBlock => flags.push('r'),
            ElementKind::SvelteRootMeta => flags.push('m'),
            _ => {}
        }
        if root.svelte.module_script == Some(id) {
            flags.push('M');
        }
    }
    let attrs: Vec<Value> = el
        .attributes
        .iter()
        .map(|a| {
            let name = a.name.slice(source);
            let value = a.value.map(|v| v.span.slice(source));
            match &a.kind {
                AttributeKind::AstroExpression(e) => {
                    json!([a.value.map(|_| name), astro_expression(source, root, *e)])
                }
                AttributeKind::AstroSpread(e) => {
                    json!([null, astro_expression(source, root, *e)])
                }
                AttributeKind::Angular(AngularAttribute::Interpolation(expressions)) => {
                    let texts: Vec<&str> =
                        expressions.iter().map(|e| e.expression.slice(source)).collect();
                    let readings: Vec<Value> = expressions
                        .iter()
                        .map(|e| json!(e.angular.as_deref().map(|e| expression(source, e))))
                        .collect();
                    json!([name, value, texts, readings])
                }
                AttributeKind::Angular(AngularAttribute::Template(bindings))
                    if a.value.is_some() =>
                {
                    json!([
                        name,
                        value,
                        ["tb", bindings.as_ref().map(|b| template_bindings(source, b))]
                    ])
                }
                AttributeKind::Angular(AngularAttribute::Event(action, _)) if value.is_some() => {
                    let action = action.as_deref().map(|action| {
                        let statements: Vec<Value> =
                            action.statements.iter().map(|s| code(source, s)).collect();
                        json!([statements, action.comment.map(|c| c.slice(source))])
                    });
                    json!([name, value, ["ac", action]])
                }
                AttributeKind::Angular(
                    AngularAttribute::Property(e, _) | AngularAttribute::TwoWay(e, _),
                ) if value.is_some() => {
                    json!([name, value, ["ex", e.as_deref().map(|e| expression(source, e))]])
                }
                AttributeKind::Plain | AttributeKind::Angular(_) => json!([name, value]),
                AttributeKind::StartTagComment(_) => json!(["comment", name]),
                AttributeKind::Svelte(svelte) => {
                    let value = a.value.map(|v| match v.quote {
                        Quote::Brace => format!("{{{}}}", v.span.slice(source)),
                        _ => v.span.slice(source).to_owned(),
                    });
                    let codes: Vec<&str> =
                        svelte.expressions.iter().map(|e| e.code.slice(source)).collect();
                    json!([name, value, codes])
                }
                AttributeKind::SvelteBraced(braced) => {
                    let kind = match braced.kind {
                        SvelteBracedKind::Shorthand => "{}",
                        SvelteBracedKind::Spread => "...",
                        SvelteBracedKind::Attach => "@attach",
                    };
                    json!([kind, braced.code.slice(source)])
                }
                AttributeKind::Vue(d) => {
                    let shorthand = d.name.slice(source);
                    let dir = match shorthand {
                        ":" | "." => "bind",
                        "@" => "on",
                        "#" => "slot",
                        name => name,
                    };
                    // Vue spells `.prop` as a `prop` modifier.
                    let modifiers: Vec<&str> = (shorthand == ".")
                        .then_some("prop")
                        .into_iter()
                        .chain(d.modifiers.iter().map(|m| m.slice(source)))
                        .collect();
                    let arg = d.argument.map(|arg| arg.span.slice(source));
                    let dynamic = d.argument.is_some_and(|arg| arg.dynamic);
                    let part =
                        |part: Option<oxc_htmlish_parser::Span>| part.map(|p| p.slice(source));
                    let v_for = d.for_expression.as_ref().map(|f| {
                        json!([part(f.value), part(f.key), part(f.index), f.source.slice(source)])
                    });
                    json!([name, value, dir, arg, dynamic, modifiers, v_for])
                }
            }
        })
        .collect();
    json!(["el", el.name.slice(source), flags, attrs, children(source, root, id)])
}
