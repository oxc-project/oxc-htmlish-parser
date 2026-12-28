//! AST snapshots: one compact tree per fixture, spans and facts included.
//!
//! `fixtures/<dialect>/*` parse as that dialect (`html`, `xhtml`, `vue`, `angular`, `astro`).
//! A fixture that fails to parse snapshots its diagnostic.
//! Review with `cargo insta review` after an intentional AST change.

use std::{fmt::Write as _, fs, path::Path};

use insta::{Settings, assert_snapshot, glob};

use oxc_htmlish_parser::{
    Allocator, Dialect, Parser, Span,
    ast::{
        AngularAttribute, AngularBlockParameterKind, AngularCode, AngularExpression,
        AngularTemplateBinding, AstroExpressionKind, Attribute, AttributeKind, Content,
        ElementKind, Interpolation, NodeId, NodeKind, Quote, Root, SvelteBranchKind, SvelteTagKind,
        Whitespace,
    },
};

mod check;

#[test]
fn ast_snapshots() {
    glob!("fixtures/*/*.{html,vue,astro,svelte}", |path| {
        let source = fs::read_to_string(path).unwrap();
        let dir = path.parent().unwrap().file_name().unwrap().to_str().unwrap();
        let dialect = match dir {
            "html" | "html-raw-text" => Dialect::Html,
            "xhtml" => Dialect::Xhtml,
            "vue" => Dialect::Vue,
            "angular" => Dialect::Angular,
            "astro" => Dialect::Astro,
            "svelte" => Dialect::Svelte,
            dir => panic!("no dialect for fixtures/{dir}"),
        };
        let allocator = Allocator::default();
        let mut parser = Parser::new(&allocator, &source, dialect);
        if dir == "html-raw-text" {
            parser = parser.with_html_raw_text();
        }
        let out = match parser.parse() {
            Ok(root) => {
                check::check(&root, NodeId::DOCUMENT).unwrap();
                let mut printer =
                    Printer { source: &source, root: &root, dialect, out: String::new(), depth: 0 };
                printer.line(&if dialect == Dialect::Svelte {
                    let svelte = root.svelte;
                    format!(
                        "Root typescript={} preserve_whitespace={}",
                        svelte.typescript, svelte.preserve_whitespace
                    )
                } else {
                    format!("Root sfc={}", root.vue.sfc)
                });
                printer.children(NodeId::DOCUMENT);
                printer.out
            }
            Err(diagnostic) => {
                // A consumer slices it
                let _ = diagnostic.span.slice(&source);
                format!("Error: {diagnostic}\n")
            }
        };
        snapshot(path, &out);
    });
}

fn snapshot(path: &Path, out: &str) {
    let file_name = path.file_name().unwrap().to_str().unwrap();
    let mut settings = Settings::clone_current();
    settings.set_snapshot_path(path.parent().unwrap());
    settings.remove_snapshot_suffix();
    settings.set_prepend_module_to_snapshot(false);
    settings.remove_input_file();
    settings.set_omit_expression(true);
    settings.bind(|| {
        assert_snapshot!(file_name.to_string(), out);
    });
}

// ---

struct Printer<'s, 'a> {
    source: &'s str,
    root: &'s Root<'a>,
    dialect: Dialect,
    out: String,
    depth: usize,
}

impl Printer<'_, '_> {
    fn line(&mut self, text: &str) {
        self.out.push_str(&"  ".repeat(self.depth));
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn children(&mut self, id: NodeId) {
        self.depth += 1;
        for (child, _) in self.root.children(id) {
            self.node(child);
        }
        self.depth -= 1;
    }

    fn node(&mut self, id: NodeId) {
        let node = &self.root[id];
        let q = |span| quoted(self.source, span);
        let head = match &node.kind {
            NodeKind::Document => unreachable!(),
            NodeKind::Element(el) => {
                let mut head = format!("Element {} {:?}", q(el.name), el.namespace);
                if el.key != el.name.slice(self.source) {
                    write!(head, " key={:?}", el.key).unwrap();
                }
                if el.void {
                    head.push_str(" void");
                }
                match el.content {
                    Content::Normal => {}
                    Content::Raw => head.push_str(" raw"),
                    Content::Escapable => head.push_str(" escapable"),
                }
                match el.kind {
                    ElementKind::Html => {}
                    ElementKind::Component => head.push_str(" component"),
                    ElementKind::AstroSlot => head.push_str(" slot"),
                    ElementKind::RootBlock => head.push_str(" root_block"),
                    ElementKind::AstroCustomElement => head.push_str(" custom_element"),
                    ElementKind::SvelteRootMeta => head.push_str(" root_meta"),
                }
                if self.root.svelte.module_script == Some(id) {
                    head.push_str(" module");
                }
                if el.self_closing {
                    head.push_str(" self_closing");
                }
                if el.ignores_first_lf {
                    head.push_str(if el.leading_lf { " leading_lf" } else { " ignores_first_lf" });
                }
                match el.end_tag {
                    Some(tag) => {
                        write!(head, " end_tag={}", q(tag.span)).unwrap();
                        if tag.name.slice(self.source) != el.name.slice(self.source) {
                            write!(head, " end_name={}", q(tag.name)).unwrap();
                        }
                        if let Some(ignored) = tag.ignored {
                            write!(head, " ignored={}", q(ignored)).unwrap();
                        }
                    }
                    None => write!(head, " no_end_tag span_end={}", node.span.end).unwrap(),
                }
                head
            }
            NodeKind::Text(text) => {
                let ws = |w: Whitespace| match w {
                    Whitespace::None => "-",
                    Whitespace::Space => "sp",
                    Whitespace::Newline => "nl",
                };
                let content = if text.is_whitespace_only() {
                    String::new()
                } else {
                    format!(" content={}", q(text.content))
                };
                format!(
                    "Text {} ({}|{}){content}",
                    q(node.span),
                    ws(text.leading),
                    ws(text.trailing)
                )
            }
            NodeKind::Interpolation(n) => format!(
                "Interpolation expression={}{}{}",
                q(Interpolation::expression(node.span)),
                if Interpolation::decodes_quote(
                    Interpolation::expression(node.span).slice(self.source),
                    self.dialect,
                ) {
                    " decodes_quote"
                } else {
                    ""
                },
                n.angular
                    .as_deref()
                    .map_or_else(String::new, |e| angular_expression(self.source, e))
            ),
            NodeKind::Comment(n) => {
                let bogus = if n.bogus { " bogus" } else { "" };
                format!("Comment{bogus} content={}", q(n.content))
            }
            NodeKind::ConditionalComment(n) => {
                let unparsed = if n.parsed { "" } else { " unparsed" };
                format!(
                    "ConditionalComment condition={} content={}{unparsed}",
                    q(n.condition),
                    q(n.content)
                )
            }
            NodeKind::ConditionalStart(n) => {
                format!("ConditionalStart condition={}", q(n.condition))
            }
            NodeKind::ConditionalEnd => format!("ConditionalEnd {}", q(node.span)),
            NodeKind::DocType(n) => format!("DocType value={}", q(n.value)),
            NodeKind::Cdata => format!("Cdata {}", q(node.span)),
            NodeKind::EndTag(tag) => format!("EndTag name={}", q(tag.name)),
            NodeKind::AstroFrontmatter(n) => format!("AstroFrontmatter code={}", q(n.code)),
            NodeKind::AstroExpression(e) => {
                let kind = match e.kind {
                    AstroExpressionKind::Code { top_level_comma: false } => "",
                    AstroExpressionKind::Code { top_level_comma: true } => " top_level_comma",
                    AstroExpressionKind::Markup => " markup",
                    AstroExpressionKind::Empty => " empty",
                };
                let spread = if e.spread { " spread" } else { "" };
                format!("AstroExpression {} code={}{kind}{spread}", q(node.span), q(e.code))
            }
            NodeKind::AstroChunk => format!("AstroChunk {}", q(node.span)),
            NodeKind::AngularBlock(b) => {
                let parameters: Vec<_> = b.parameters.iter().map(|p| q(p.span)).collect();
                let close = b.close.map_or("no_body".to_string(), |c| format!("close={}", q(c)));
                let connected = if b.connected { " connected" } else { "" };
                format!(
                    "Block {:?} name={} parameters={parameters:?} open={} {close}{connected}",
                    b.kind,
                    q(b.name),
                    q(b.open)
                )
            }
            NodeKind::SvelteTag(tag) => {
                let kind = match tag.kind {
                    SvelteTagKind::Const { pattern, value } => {
                        format!("Const pattern={} value={}", q(pattern), q(value))
                    }
                    kind => format!("{kind:?}"),
                };
                format!("SvelteTag {kind} code={}", q(tag.code))
            }
            NodeKind::SvelteBlock(b) => {
                format!("SvelteBlock {} {} close={}", b.kind.name(), q(node.span), q(b.close))
            }
            NodeKind::SvelteBranch(b) => {
                let o = |span: Option<Span>| span.map_or("-".to_string(), q);
                let kind = match b.kind {
                    SvelteBranchKind::If { test } => format!("If test={}", q(test)),
                    SvelteBranchKind::ElseIf { test } => format!("ElseIf test={}", q(test)),
                    SvelteBranchKind::Else => "Else".to_string(),
                    SvelteBranchKind::Each(e) => format!(
                        "Each expression={} pattern={} index={} key={}",
                        q(e.expression),
                        o(e.pattern),
                        o(e.index),
                        o(e.key)
                    ),
                    SvelteBranchKind::Await { expression, branch } => format!(
                        "Await expression={}{}",
                        q(expression),
                        branch.map_or_else(String::new, |b| format!(
                            " {} pattern={}",
                            if b.catch { "catch" } else { "then" },
                            o(b.pattern)
                        ))
                    ),
                    SvelteBranchKind::Then { pattern } => format!("Then pattern={}", o(pattern)),
                    SvelteBranchKind::Catch { pattern } => format!("Catch pattern={}", o(pattern)),
                    SvelteBranchKind::Key { expression } => {
                        format!("Key expression={}", q(expression))
                    }
                    SvelteBranchKind::Snippet { name, type_parameters, parameters } => format!(
                        "Snippet name={} type_parameters={} parameters={}",
                        q(name),
                        o(type_parameters),
                        q(parameters)
                    ),
                };
                format!("SvelteBranch {kind} open={}", q(b.open))
            }
            NodeKind::AngularIcu(n) => {
                format!("Icu expression={} type={}", q(n.expression), q(n.type_name))
            }
            NodeKind::AngularIcuCase(n) => {
                format!("IcuCase value={} open={}", q(n.value), n.open)
            }
            NodeKind::AngularLetDeclaration(n) => format!(
                "LetDeclaration name={} value={}{}",
                q(n.name),
                q(n.value),
                n.angular
                    .as_deref()
                    .map_or_else(String::new, |e| angular_expression(self.source, e))
            ),
        };
        self.line(&head);
        if let NodeKind::AngularBlock(block) = &node.kind {
            self.depth += 1;
            for parameter in &block.parameters {
                self.block_parameter(&parameter.kind);
                if let AngularBlockParameterKind::Plain(Some(angular))
                | AngularBlockParameterKind::ForOf { angular: Some(angular), .. }
                | AngularBlockParameterKind::Track { angular: Some(angular), .. }
                | AngularBlockParameterKind::When { angular: Some(angular), .. } =
                    &parameter.kind
                {
                    self.line(&format!("% expression{}", angular_expression(self.source, angular)));
                }
                if let AngularBlockParameterKind::On { triggers, .. } = &parameter.kind {
                    for options in triggers.iter().filter_map(|trigger| trigger.options.as_deref())
                    {
                        self.line(&format!(
                            "% options{}",
                            angular_expression(self.source, options)
                        ));
                    }
                }
            }
            self.depth -= 1;
        }
        if let NodeKind::Element(el) = &node.kind {
            self.depth += 1;
            for attribute in &el.attributes {
                self.attribute(attribute);
            }
            self.depth -= 1;
        }
        self.children(id);
    }

    fn block_parameter(&mut self, kind: &AngularBlockParameterKind<'_>) {
        let q = |span| quoted(self.source, span);
        let line = match kind {
            AngularBlockParameterKind::Plain(_) => return,
            AngularBlockParameterKind::ForOf { item, expression, .. } => {
                format!("% for item={} of={}", q(*item), q(*expression))
            }
            AngularBlockParameterKind::Track { expression, .. } => {
                format!("% track {}", q(*expression))
            }
            AngularBlockParameterKind::Let(variables) => {
                let variables: Vec<_> =
                    variables.iter().map(|v| format!("{} = {}", q(v.name), q(v.value))).collect();
                format!("% let {}", variables.join(", "))
            }
            AngularBlockParameterKind::As { alias } => format!("% as {}", q(*alias)),
            AngularBlockParameterKind::When { prefix, keyword, expression, .. } => {
                let prefix = prefix.map_or_else(String::new, |p| format!("{} ", q(p)));
                format!("% {prefix}{} {}", q(*keyword), q(*expression))
            }
            AngularBlockParameterKind::On { prefix, keyword, triggers } => {
                let prefix = prefix.map_or_else(String::new, |p| format!("{} ", q(p)));
                let triggers: Vec<_> = triggers
                    .iter()
                    .map(|trigger| match &trigger.parameters {
                        None => q(trigger.name),
                        Some(parameters) => {
                            let parameters: Vec<_> = parameters.iter().map(|&p| q(p)).collect();
                            format!("{}({})", q(trigger.name), parameters.join(", "))
                        }
                    })
                    .collect();
                format!("% {prefix}{} {}", q(*keyword), triggers.join(", "))
            }
        };
        self.line(&line);
    }

    fn attribute(&mut self, attribute: &Attribute<'_>) {
        let mut line = format!("@{}", quoted(self.source, attribute.name));
        if let Some(value) = attribute.value {
            let quote = match value.quote {
                Quote::None => "",
                Quote::Single => "'",
                Quote::Double => "\"",
                Quote::Brace => "{",
                Quote::Backtick => "`",
            };
            write!(line, " ={quote} {}", quoted(self.source, value.span)).unwrap();
        }
        match &attribute.kind {
            AttributeKind::Plain => {}
            AttributeKind::AstroExpression(_) => line.push_str(" expression"),
            AttributeKind::AstroSpread(_) => line.push_str(" spread"),
            AttributeKind::StartTagComment(kind) => write!(line, " comment({kind:?})").unwrap(),
            AttributeKind::Angular(kind) => {
                let name = match kind {
                    AngularAttribute::Property(..) => "Property",
                    AngularAttribute::Event(..) => "Event",
                    AngularAttribute::TwoWay(..) => "TwoWay",
                    AngularAttribute::Template(_) => "Template",
                    AngularAttribute::I18n => "I18n",
                    AngularAttribute::Interpolation(_) => "Interpolation",
                };
                let target = kind.target(attribute.name).slice(self.source);
                write!(line, " {name} target={target:?}").unwrap();
                if let AngularAttribute::Interpolation(expressions) = kind {
                    let texts: Vec<_> =
                        expressions.iter().map(|e| e.expression.slice(self.source)).collect();
                    write!(line, " {texts:?}").unwrap();
                    for e in expressions.iter() {
                        if let Some(angular) = &e.angular {
                            line.push_str(&angular_expression(self.source, angular));
                        }
                    }
                }
                if let AngularAttribute::Property(Some(expression), _)
                | AngularAttribute::TwoWay(Some(expression), _) = kind
                {
                    line.push_str(&angular_expression(self.source, expression));
                }
                if let AngularAttribute::Event(Some(action), _) = kind {
                    let statements: Vec<_> = action
                        .statements
                        .iter()
                        .map(|s| format!("{:?}", s.span.slice(self.source)))
                        .collect();
                    write!(line, " statements=[{}]", statements.join(", ")).unwrap();
                    if let Some(comment) = action.comment {
                        write!(line, " comment={:?}", comment.slice(self.source)).unwrap();
                    }
                }
                if let AngularAttribute::Template(Some(bindings)) = kind {
                    let s = |span: Option<Span>| span.map(|span| span.slice(self.source));
                    for binding in bindings.iter() {
                        match binding {
                            AngularTemplateBinding::Expression {
                                key,
                                expression,
                                angular,
                                alias,
                            } => {
                                write!(
                                    line,
                                    " [{:?}: {:?}{}{}]",
                                    s(*key),
                                    s(*expression),
                                    angular.as_deref().map_or_else(String::new, |e| {
                                        angular_expression(self.source, e)
                                    }),
                                    alias.map_or_else(String::new, |a| format!(
                                        " as {:?}",
                                        s(Some(a))
                                    ))
                                )
                            }
                            AngularTemplateBinding::Let { name, value } => {
                                write!(line, " [let {:?} = {:?}]", s(Some(*name)), s(*value))
                            }
                            AngularTemplateBinding::As { key, alias } => {
                                write!(line, " [{:?} as {:?}]", s(Some(*key)), s(Some(*alias)))
                            }
                        }
                        .unwrap();
                    }
                }
            }
            AttributeKind::SvelteBraced(braced) => {
                write!(line, " {:?} code={}", braced.kind, quoted(self.source, braced.code))
                    .unwrap();
            }
            AttributeKind::Svelte(svelte) => {
                if let Some(directive) = &svelte.directive {
                    write!(
                        line,
                        " {:?} name={:?}",
                        directive.kind,
                        directive.name.slice(self.source)
                    )
                    .unwrap();
                    if !directive.modifiers.is_empty() {
                        let modifiers: Vec<_> =
                            directive.modifiers.iter().map(|m| m.slice(self.source)).collect();
                        write!(line, " modifiers={modifiers:?}").unwrap();
                    }
                }
                for e in &svelte.expressions {
                    write!(line, " {{{}}}", quoted(self.source, e.code)).unwrap();
                }
            }
            AttributeKind::Vue(directive) => {
                write!(line, " vue name={:?}", directive.name.slice(self.source)).unwrap();
                if let Some(argument) = directive.argument {
                    let dynamic = if argument.dynamic { " dynamic" } else { "" };
                    write!(line, " arg={:?}{dynamic}", argument.span.slice(self.source)).unwrap();
                }
                if !directive.modifiers.is_empty() {
                    let modifiers: Vec<_> =
                        directive.modifiers.iter().map(|m| m.slice(self.source)).collect();
                    write!(line, " modifiers={modifiers:?}").unwrap();
                }
                if let Some(v_for) = &directive.for_expression {
                    let part = |part: Option<Span>| part.map(|part| part.slice(self.source));
                    write!(
                        line,
                        " for=({:?} {:?} {:?} {:?} {} {:?})",
                        v_for.aliases.slice(self.source),
                        part(v_for.value),
                        part(v_for.key),
                        part(v_for.index),
                        v_for.operator.slice(self.source),
                        v_for.source.slice(self.source),
                    )
                    .unwrap();
                }
            }
        }
        self.line(&line);
        if let AttributeKind::AstroExpression(expression) | AttributeKind::AstroSpread(expression) =
            attribute.kind
        {
            self.depth += 1;
            self.node(expression);
            self.depth -= 1;
        }
    }
}

/// `[a..b] "slice"`: the slice makes offsets reviewable.
fn quoted(source: &str, span: Span) -> String {
    format!("[{}..{}] {:?}", span.start, span.end, span.slice(source))
}

/// ` code="a" | p["x", "y"] comment="// c"`; a nested pipe after its piece, ` {"(b | q)": code="b" | q[]}`
fn angular_expression(source: &str, e: &AngularExpression<'_>) -> String {
    let piece = |code: &AngularCode| {
        let mut out = format!("{:?}", code.span.slice(source));
        for n in &code.nested {
            let expression = angular_expression(source, &n.expression);
            write!(out, " {{{:?}:{expression}}}", n.span.slice(source)).unwrap();
        }
        out
    };
    let mut out = format!(" code={}", piece(&e.code));
    for pipe in &e.pipes {
        let arguments: Vec<_> = pipe.arguments.iter().map(piece).collect();
        write!(out, " | {}[{}]", pipe.name.slice(source), arguments.join(", ")).unwrap();
    }
    if let Some(comment) = e.comment {
        write!(out, " comment={:?}", comment.slice(source)).unwrap();
    }
    out
}
