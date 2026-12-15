//! The AST invariants a formatter relies on, shared by `tests/ast.rs` and `tasks/sig` (the differential fuzz):
//! links are consistent (`next` chains end at `last_child`);
//! siblings are ordered and disjoint, inside their parent, and so are attributes inside the start tag;
//! an attribute holds its name, then its value; a directive's parts are in the name, in order, and `v-for`'s in the value;
//! a block's parameters are in its start, in order, and their parts in each; a microsyntax's parts are in the value;
//! a Svelte tag's parts are in its braces, and a value's `{}` in the value, in order.

use oxc_htmlish_parser::{
    Span,
    ast::{
        AngularAttribute, AngularBlockParameterKind, AngularTemplateBinding, AstroExpressionKind,
        AttributeKind, NodeId, NodeKind, Quote, Root, SvelteBranchKind, SvelteTagKind,
    },
};

/// The first broken invariant under `id`.
pub fn check(root: &Root<'_>, id: NodeId) -> Result<(), String> {
    let parent = &root[id];
    let inner = match &parent.kind {
        NodeKind::Element(el) => {
            let mut at = el.name.end;
            for attribute in &el.attributes {
                let (span, name) = (attribute.span(), attribute.name);
                if !(at <= span.start && span.end <= el.start_tag.end) {
                    return Err(format!("attribute {span:?} after {at} in {:?}", el.start_tag));
                }
                at = span.end;
                let value = attribute.value.map_or(Span::empty(name.end), |v| v.span);
                if ![span.start, name.start, name.end, value.start, value.end, span.end].is_sorted()
                {
                    return Err(format!("name {name:?} and value {value:?} in {span:?}"));
                }
                // A new kind lists its own parts here
                let parts: Vec<Span> = match &attribute.kind {
                    AttributeKind::Plain | AttributeKind::StartTagComment(_) => Vec::new(),
                    // Its node: the value with its delimiters, or the attribute without one, its parent the element but none of its children
                    AttributeKind::AstroExpression(expression)
                    | AttributeKind::AstroSpread(expression) => {
                        let node = &root[*expression];
                        let delimited = attribute
                            .value
                            .map_or(name, |v| Span::new(v.span.start - 1, v.span.end + 1));
                        if node.parent != Some(id)
                            || node.span != delimited
                            || !matches!(node.kind, NodeKind::AstroExpression(_))
                            || root.children(id).any(|(child, _)| child == *expression)
                        {
                            return Err(format!("expression {node:?} of {span:?}"));
                        }
                        check(root, *expression)?;
                        Vec::new()
                    }
                    AttributeKind::Angular(kind) => {
                        if let AngularAttribute::Template(Some(bindings)) = kind {
                            let parts = bindings.iter().flat_map(|binding| match binding {
                                AngularTemplateBinding::Expression {
                                    key,
                                    expression,
                                    alias,
                                    ..
                                } => [*key, *expression, *alias],
                                AngularTemplateBinding::Let { name, value } => {
                                    [Some(*name), *value, None]
                                }
                                AngularTemplateBinding::As { key, alias } => {
                                    [Some(*key), Some(*alias), None]
                                }
                            });
                            if bindings.is_empty()
                                || !parts
                                    .flatten()
                                    .all(|part| value.start <= part.start && part.end <= value.end)
                            {
                                return Err(format!("template bindings {bindings:?} in {value:?}"));
                            }
                        }
                        if let AngularAttribute::Interpolation(expressions) = kind
                            && !expressions
                                .iter()
                                .map(|e| e.expression)
                                .all(|e| value.start + 2 <= e.start && e.end + 2 <= value.end)
                        {
                            return Err(format!("interpolations {expressions:?} in {value:?}"));
                        }
                        vec![kind.target(name)]
                    }
                    AttributeKind::SvelteBraced(braced) => vec![braced.code],
                    AttributeKind::Svelte(svelte) => {
                        // Each `{}` in the value, in order, its code inside its braces
                        let delimited = match attribute.value {
                            Some(v) if v.quote == Quote::Brace => {
                                Span::new(v.span.start - 1, v.span.end + 1)
                            }
                            _ => value,
                        };
                        let bounds = svelte.expressions.iter().flat_map(|e| {
                            [
                                e.span.start,
                                e.span.start + 1,
                                e.code.start,
                                e.code.end,
                                e.span.end - 1,
                                e.span.end,
                            ]
                        });
                        if !std::iter::once(delimited.start)
                            .chain(bounds)
                            .chain([delimited.end])
                            .is_sorted()
                        {
                            return Err(format!(
                                "expressions {:?} in {value:?}",
                                svelte.expressions
                            ));
                        }
                        svelte
                            .directive
                            .iter()
                            .flat_map(|d| {
                                std::iter::once(d.name).chain(d.modifiers.iter().copied())
                            })
                            .collect()
                    }
                    AttributeKind::Vue(directive) => {
                        if let Some(v_for) = &directive.for_expression {
                            let aliases =
                                [v_for.value, v_for.key, v_for.index].into_iter().flatten();
                            let bounds = [value.start, v_for.aliases.start]
                                .into_iter()
                                .chain(aliases.flat_map(|part| [part.start, part.end]))
                                .chain([
                                    v_for.aliases.end,
                                    v_for.operator.start,
                                    v_for.operator.end,
                                ])
                                .chain([v_for.source.start, v_for.source.end, value.end]);
                            if !bounds.is_sorted() {
                                return Err(format!("v-for parts {v_for:?} in {value:?}"));
                            }
                        }
                        std::iter::once(directive.name)
                            .chain(directive.argument.map(|argument| argument.span))
                            .chain(directive.modifiers.iter().copied())
                            .collect()
                    }
                };
                let bounds = parts.iter().flat_map(|part| [part.start, part.end]);
                if !std::iter::once(name.start).chain(bounds).chain([name.end]).is_sorted() {
                    return Err(format!("directive parts {parts:?} in {name:?}"));
                }
            }
            Span::new(el.start_tag.end, el.end_tag.map_or(parent.span.end, |tag| tag.span.start))
        }
        NodeKind::ConditionalComment(n) => n.content,
        NodeKind::AngularBlock(b) => {
            let mut at = b.open.start;
            for parameter in &b.parameters {
                let span = parameter.span;
                let parts: Vec<Span> = match &parameter.kind {
                    AngularBlockParameterKind::Plain(_) => vec![],
                    AngularBlockParameterKind::ForOf { item, expression, .. } => {
                        vec![*item, *expression]
                    }
                    AngularBlockParameterKind::Track { expression, .. } => vec![*expression],
                    AngularBlockParameterKind::Let(variables) => {
                        variables.iter().flat_map(|v| [v.name, v.value]).collect()
                    }
                    AngularBlockParameterKind::As { alias } => vec![*alias],
                    AngularBlockParameterKind::When { prefix, keyword, expression, .. } => {
                        prefix.iter().copied().chain([*keyword, *expression]).collect()
                    }
                    AngularBlockParameterKind::On { prefix, keyword, triggers } => prefix
                        .iter()
                        .copied()
                        .chain([*keyword])
                        .chain(triggers.iter().flat_map(|trigger| {
                            std::iter::once(trigger.name)
                                .chain(trigger.parameters.iter().flatten().copied())
                        }))
                        .collect(),
                };
                let bounds = parts.iter().flat_map(|part| [part.start, part.end]);
                let bounds =
                    [at, span.start].into_iter().chain(bounds).chain([span.end, b.open.end]);
                if !bounds.is_sorted() {
                    return Err(format!(
                        "block parameter {parameter:?} after {at} in {:?}",
                        b.open
                    ));
                }
                at = span.end;
            }
            Span::new(b.open.end, b.close.map_or(parent.span.end, |c| c.start))
        }
        NodeKind::AngularIcuCase(c) => Span::new(c.open + 1, parent.span.end - 1),
        NodeKind::SvelteTag(tag) => {
            let parts = match tag.kind {
                SvelteTagKind::Const { pattern, value } => vec![pattern, value],
                _ => vec![],
            };
            let bounds = parts.iter().flat_map(|part| [part.start, part.end]);
            let bounds = [parent.span.start + 1, tag.code.start]
                .into_iter()
                .chain(bounds)
                .chain([tag.code.end, parent.span.end - 1]);
            if !bounds.is_sorted() {
                return Err(format!("tag {tag:?} in {:?}", parent.span));
            }
            Span::empty(parent.span.end)
        }
        // Its branches, from its start up to its closing tag, which ends it
        NodeKind::SvelteBlock(b) => {
            let branches =
                root.children(id).all(|(_, n)| matches!(n.kind, NodeKind::SvelteBranch(_)));
            let first = root.children(id).next().map(|(_, n)| n.span.start);
            if !branches || first != Some(parent.span.start) || b.close.end != parent.span.end {
                return Err(format!("block {b:?} in {:?}", parent.span));
            }
            Span::new(parent.span.start, b.close.start)
        }
        NodeKind::SvelteBranch(b) => {
            let parts: Vec<Span> = match b.kind {
                SvelteBranchKind::If { test } | SvelteBranchKind::ElseIf { test } => vec![test],
                SvelteBranchKind::Else => vec![],
                SvelteBranchKind::Each(each) => {
                    [Some(each.expression), each.pattern, each.index, each.key]
                        .into_iter()
                        .flatten()
                        .collect()
                }
                SvelteBranchKind::Await { expression, branch } => {
                    std::iter::once(expression).chain(branch.and_then(|b| b.pattern)).collect()
                }
                SvelteBranchKind::Then { pattern } | SvelteBranchKind::Catch { pattern } => {
                    pattern.into_iter().collect()
                }
                SvelteBranchKind::Key { expression } => vec![expression],
                SvelteBranchKind::Snippet { name, type_parameters, parameters } => {
                    std::iter::once(name).chain(type_parameters).chain([parameters]).collect()
                }
            };
            let bounds = parts.iter().flat_map(|part| [part.start, part.end]);
            let bounds = [parent.span.start, b.open.start]
                .into_iter()
                .chain(bounds)
                .chain([b.open.end, parent.span.end]);
            if !bounds.is_sorted() {
                return Err(format!("branch {b:?} in {:?}", parent.span));
            }
            Span::new(b.open.end, parent.span.end)
        }
        NodeKind::AstroExpression(e) => {
            let chunks = root.children(id).count();
            if !(parent.span.start <= e.code.start && e.code.end <= parent.span.end)
                || match e.kind {
                    AstroExpressionKind::Code { .. } => false,
                    AstroExpressionKind::Markup => chunks != 1,
                    AstroExpressionKind::Empty => chunks != 0,
                }
                || root.children(id).any(|(_, n)| !matches!(n.kind, NodeKind::AstroChunk))
            {
                return Err(format!("expression {e:?} in {:?} with {chunks} chunks", parent.span));
            }
            e.code
        }
        _ => parent.span,
    };
    let mut at = inner.start;
    let mut prev = None;
    for (child, node) in root.children(id) {
        if node.parent != Some(id) {
            return Err(format!("{child:?} links to parent {:?}, not {id:?}", node.parent));
        }
        let span = node.span;
        if !(at <= span.start && span.start < span.end && span.end <= inner.end) {
            return Err(format!("{span:?} after {at} in {inner:?}"));
        }
        at = span.end;
        prev = Some(child);
        check(root, child)?;
    }
    if parent.last_child != prev {
        return Err(format!("{id:?} ends at {:?}, its last child is {prev:?}", parent.last_child));
    }
    Ok(())
}
