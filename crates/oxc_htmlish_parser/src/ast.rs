//! AST node definitions.
//!
//! - Every node lives in one list ([`Root::nodes`]), linked by [`NodeId`]s to its parent, next sibling and children:
//!   a formatter walks up and down and keys its own tables by `NodeId`.
//! - No cooked values: names, attribute values and text are [`Span`]s into the original source.
//!   Entities are never decoded.
//! - Facts a printer would otherwise re-derive from the source or the tag table
//!   (whitespace around text, how a tag was written, void and raw text elements, directive parts and binding kinds,
//!   `v-for`'s, `@for`'s and a microsyntax's splits) are fields; spans that follow from others are methods
//!   ([`Attribute::span`], [`AngularAttribute::target`]).
//! - Formatter policy (CSS display, whitespace sensitivity) stays out.
//! - A type or variant only one dialect has is named with its prefix ([`VueDirective`], [`NodeKind::AngularBlock`]);
//!   one several share has none ([`Interpolation`], `{{ }}` in Vue and Angular).
//!
//! A dialect's constructs slot in as [`NodeKind`] / [`AttributeKind`] variants of its own.

use std::num::NonZeroU32;

use oxc_allocator::{ArenaBox, ArenaVec};

use crate::span::Span;

/// The parsed document.
#[derive(Debug)]
pub struct Root<'a> {
    /// Every node, in document order, but an Astro attribute's expression ([`AttributeKind::AstroExpression`]), before its element;
    /// the first is the document itself ([`NodeId::DOCUMENT`]).
    pub nodes: ArenaVec<'a, Node<'a>>,
    /// Vue only: what its compiler reads of the file as a whole.
    pub vue: VueRoot,
    /// Svelte only: what its compiler reads of the component apart from its fragment (its AST's `Root`).
    pub svelte: SvelteRoot,
}

/// [`Root::vue`].
#[derive(Clone, Copy, Debug, Default)]
pub struct VueRoot {
    /// The root elements are SFC blocks.
    /// `false` when the file was read as plain HTML (a root `<html>` or `<!doctype html>`).
    pub sfc: bool,
}

/// [`Root::svelte`].
#[derive(Clone, Copy, Debug, Default)]
pub struct SvelteRoot {
    /// A `<script lang="ts">` makes the component's code TypeScript, its template's too
    /// (as its compiler finds one: a `lang="ts"` before a `<script`'s first `>`, outside comments).
    pub typescript: bool,
    /// The root `<script module>` (`context="module"` too), its AST's `module`; another root `<script>` is its `instance`.
    pub module_script: Option<NodeId>,
    /// `<svelte:options preserveWhitespace />` (a `{true}` value too, not `{false}`), its AST's `options.preserveWhitespace`,
    /// which keeps the whitespace at its fragments' edges.
    pub preserve_whitespace: bool,
}

impl<'a> Root<'a> {
    /// The children of `id`, in order.
    pub fn children(&self, id: NodeId) -> impl Iterator<Item = (NodeId, &Node<'a>)> {
        std::iter::successors(self[id].first_child, |&child| self[child].next)
            .map(|child| (child, &self[child]))
    }
}

impl<'a> std::ops::Index<NodeId> for Root<'a> {
    type Output = Node<'a>;

    fn index(&self, id: NodeId) -> &Node<'a> {
        &self.nodes[id.index()]
    }
}

/// A node's index in [`Root::nodes`]; `Option<NodeId>` is 4 bytes.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct NodeId(NonZeroU32);

impl NodeId {
    pub const DOCUMENT: Self = Self(NonZeroU32::MIN);

    /// # Panics
    /// When `index` does not fit in `u32` (the parser rejects sources that large first).
    pub fn from_index(index: usize) -> Self {
        Self(NonZeroU32::new(u32::try_from(index + 1).unwrap()).unwrap())
    }

    pub fn index(self) -> usize {
        self.0.get() as usize - 1
    }
}

#[derive(Debug)]
pub struct Node<'a> {
    pub kind: NodeKind<'a>,
    pub span: Span,
    /// `None` for the document only.
    pub parent: Option<NodeId>,
    pub next: Option<NodeId>,
    pub first_child: Option<NodeId>,
    pub last_child: Option<NodeId>,
}

#[derive(Debug)]
pub enum NodeKind<'a> {
    Document,
    Element(ArenaBox<'a, Element<'a>>),
    /// Character data between markup, never empty. Whitespace-only text is kept.
    Text(Text),
    /// `{{ }}` (Vue, Angular).
    Interpolation(Interpolation<'a>),
    Comment(Comment),
    /// `<!--[if IE]> … <![endif]-->`; its content is the node's children.
    ConditionalComment(ArenaBox<'a, ConditionalComment>),
    /// `<!--[if IE]><!-->`.
    ConditionalStart(ConditionalStart),
    /// `<!--<![endif]-->`.
    ConditionalEnd,
    DocType(DocType),
    Cdata,
    /// An Angular control flow block (`@if (a) { … }`); its content is the node's children.
    AngularBlock(ArenaBox<'a, AngularBlock<'a>>),
    /// `@let name = value;` (Angular).
    AngularLetDeclaration(ArenaBox<'a, AngularLetDeclaration<'a>>),
    /// An Angular ICU expression (`{n, plural, =0 {none} other {many}}`); its cases are the node's children.
    AngularIcu(ArenaBox<'a, AngularIcu>),
    /// A case of an [`NodeKind::AngularIcu`] (`=0 {none}`); its content is the node's children.
    AngularIcuCase(AngularIcuCase),
    /// The end tag of an `html`, `head` or `body` whose start tag is omitted (`<title>t</title></head>`):
    /// HTML inserts the element around the content, which stays where it is; the end tag follows it.
    EndTag(ArenaBox<'a, EndTag>),
    /// Astro's frontmatter, `---` through `---`: the first node, but for the text before it (which its compiler ignores).
    AstroFrontmatter(AstroFrontmatter),
    /// An Astro expression, `{` through `}`, or a template literal value's backtick through backtick
    /// (an attribute's, its value or the attribute: [`AttributeKind::AstroExpression`]);
    /// its markup chunks are the node's children ([`NodeKind::AstroChunk`]).
    AstroExpression(AstroExpression),
    /// Markup in an [`NodeKind::AstroExpression`]: an element, or siblings with only whitespace and comments between
    /// (`<p/> <q/>`), all of a `markup` one's; its nodes are the node's children.
    AstroChunk,
    /// A Svelte tag, `{` through `}`: an expression (`{a}`), `{@html}`, `{@render}`, `{@const}`, `{@debug}` or a declaration (`{let a = 1}`).
    SvelteTag(ArenaBox<'a, SvelteTag>),
    /// A Svelte block, its first branch's opening tag (`{#if a}`) through its closing tag (`{/if}`);
    /// its branches are the node's children ([`NodeKind::SvelteBranch`]).
    SvelteBlock(SvelteBlock),
    /// A branch of a [`NodeKind::SvelteBlock`]: its opening tag (`{#if a}`, `{:else}`) and its content (the node's children),
    /// up to the next branch's opening tag or the block's closing tag.
    SvelteBranch(ArenaBox<'a, SvelteBranch>),
}

#[derive(Debug)]
pub struct Element<'a> {
    /// The tag name as written; empty for an Astro fragment (`<>` … `</>`), at its `>`
    /// (JSX's whitespace and comments may come before a name: `< p>`, `</* c */p>`; the `<` is [`Element::start_tag`]'s start,
    /// and those comments are in no node: the source between holds them).
    /// In Astro through the TypeScript type arguments after it (`C<T>` of `<C<T>>`, `C <T>` of `<C <T>>`),
    /// which [`Element::key`] goes without: the bare name ends `key.len()` bytes after the start.
    pub name: Span,
    /// The name the tag table is keyed by: lowercased in HTML and Angular, as written in a Vue SFC and in Astro
    /// (without its type arguments); in Angular without its namespace prefix (`svg:rect` is `rect`).
    pub key: &'a str,
    pub namespace: Namespace,
    /// In order, Angular's, Astro's and Svelte's start-tag comments among them ([`AttributeKind::StartTagComment`]).
    pub attributes: ArenaVec<'a, Attribute<'a>>,
    /// `<name …>`, including the `/>` when written; in a Vue SFC, a start tag a `</` ends has no `>` (`<C a="b"</C>`).
    pub start_tag: Span,
    /// The start tag ends with `/>`.
    /// In HTML this closes only void and foreign elements; elsewhere the `/` is ignored and the element has children.
    pub self_closing: bool,
    /// A void element: never has children or an end tag.
    pub void: bool,
    /// How the content between the tags was read.
    pub content: Content,
    /// What the dialect's compiler makes of it; [`ElementKind::Html`] for every element in HTML and Angular, whose compilers mark none.
    pub kind: ElementKind,
    /// HTML drops a line break right after the start tag (`pre` / `textarea` / `listing`, in the HTML namespace).
    pub ignores_first_lf: bool,
    /// That line break was there; it is not part of any child.
    pub leading_lf: bool,
    /// The end tag as written.
    /// `None` for void and self-closed elements, and for elements closed implicitly or by EOF.
    pub end_tag: Option<EndTag>,
}

#[derive(Clone, Copy, Debug)]
pub struct EndTag {
    /// `</name>`.
    pub span: Span,
    /// The name as written, which may differ in case from the start tag's; the `/` of htm's `<//>`, empty for an Astro fragment's `</>`.
    pub name: Span,
    /// What follows the name before the `>`, trimmed, which HTML ignores (`foo` of `</div foo>`).
    pub ignored: Option<Span>,
}

/// What the dialect's compiler makes of an element, by its name and place (Astro's `is:inline` too).
///
/// Rendered as its tags, by a component, or read apart from the markup.
/// Vue's compiler renders a component by its name at runtime, which marks none: a Vue element is [`Self::Html`] but an SFC block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ElementKind {
    /// Written into the page as its tags (an Astro fragment `<>` too, whose children are).
    #[default]
    Html,
    /// A root element its compiler reads apart from the markup: a Vue SFC block (`<template>`, `<script>`, `<style>`, a custom block),
    /// Svelte's `<script>` and `<style>` (its AST's `instance`, `module`, `css`).
    RootBlock,
    /// A component, its attributes passed as props:
    /// - Astro (`$$renderComponent`, its children as slots): a name starting in an ASCII uppercase letter or holding `.` or `:` (`Card.Header`)
    /// - Svelte (its AST's `Component`, `SvelteComponent` and `SvelteSelf`): by `regex_valid_component_name`,
    ///   a name starting in an uppercase letter or holding `.`, but none holding `:` or `-`; `<svelte:component>` and `<svelte:self>`
    Component,
    /// A Svelte element only the root may hold (its `root_only_meta_tags`, by its name: it reports one elsewhere), rendering nothing where it is written:
    /// `<svelte:head>` (its content renders in the document's head), `<svelte:options>` (its AST's `options`),
    /// `<svelte:window>`, `<svelte:document>` and `<svelte:body>`.
    SvelteRootMeta,
    /// An Astro custom element, a name holding `-` that is no [`Self::Component`]'s (`is_custom_element` in `@astrojs/compiler-rs`):
    /// rendered by `$$renderComponent` too, its attributes as props, but its children as an HTML element's.
    AstroCustomElement,
    /// An Astro `<slot>` without `is:inline` (`$$renderSlot`): the children its component is passed, or its own as the fallback.
    AstroSlot,
}

impl ElementKind {
    /// Astro's compiler renders an element of this name (its [`Element::key`]) by `$$renderComponent`,
    /// a [`Self::Component`] or a [`Self::AstroCustomElement`],
    /// for a reader that has only the name (`is_component_name || is_custom_element` in `@astrojs/compiler-rs`).
    pub fn is_astro_component_name(key: &str) -> bool {
        Self::astro_name(key) != Self::Html
    }

    /// What Astro's compiler renders an element of this name as, a `<slot>` aside.
    pub(crate) fn astro_name(key: &str) -> Self {
        if key.starts_with(|c: char| c.is_ascii_uppercase()) || key.contains(['.', ':']) {
            Self::Component
        } else if key.contains('-') {
            Self::AstroCustomElement
        } else {
            Self::Html
        }
    }

    /// Its compiler renders it by a component, its attributes passed as props: a [`Self::Component`] or a [`Self::AstroCustomElement`].
    pub fn renders_component(self) -> bool {
        matches!(self, Self::Component | Self::AstroCustomElement)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Content {
    /// Markup.
    #[default]
    Normal,
    /// No markup until the end tag (or EOF for `plaintext`), as in `script`, `style`,
    /// a Vue SFC block or an Astro element with `is:raw`.
    Raw,
    /// No markup until the end tag, but `{{ }}` still splits (Vue, Angular): `textarea`, `title`.
    Escapable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Namespace {
    Html,
    Svg,
    MathMl,
}

#[derive(Debug)]
pub struct Attribute<'a> {
    pub name: Span,
    pub value: Option<AttributeValue>,
    pub kind: AttributeKind<'a>,
}

impl Attribute<'_> {
    /// From the name through the value's closing quote.
    pub fn span(&self) -> Span {
        let end = self
            .value
            .map_or(self.name.end, |value| value.span.end + u32::from(value.quote != Quote::None));
        Span::new(self.name.start, end)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AttributeValue {
    /// The value without its quotes.
    pub span: Span,
    pub quote: Quote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quote {
    None,
    Single,
    Double,
    /// Astro: `{` and `}`.
    Brace,
    /// Astro: a template literal's backticks.
    Backtick,
}

#[derive(Debug)]
pub enum AttributeKind<'a> {
    Plain,
    Vue(ArenaBox<'a, VueDirective<'a>>),
    /// An Angular or Astro start-tag comment, among the attributes as written: [`Attribute::name`] is all of it, and there is no value.
    StartTagComment(StartTagComment),
    Angular(AngularAttribute<'a>),
    /// An Astro expression: the value's (`a={b}`, ``a=`b` ``), or a shorthand's, which [`Attribute::name`] is all of (`{a}`, and no value).
    /// The node is reached from here only: its parent is the element, but it is none of its children.
    AstroExpression(NodeId),
    /// An Astro spread attribute (`{...a}`, `{ ...a }`, only whitespace before the `...`), which [`Attribute::name`] is all of, and no value:
    /// its expression, whose code is the argument after the `...`; reached as [`Self::AstroExpression`]'s.
    AstroSpread(NodeId),
    /// A Svelte directive (`bind:value`, `on:click|once`), or a value with `{}` in it (`a={b}`, `a="x {b}"`).
    Svelte(ArenaBox<'a, SvelteAttribute<'a>>),
    /// A Svelte attribute in braces (`{a}`, `{...a}`, `{@attach a}`), which [`Attribute::name`] is all of, and no value.
    SvelteBraced(SvelteBraced),
}

/// The kind of a start-tag comment ([`AttributeKind::StartTagComment`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartTagComment {
    /// `//` up to the line break, its trailing whitespace left out (the `>` it runs past is in it: `<div // c>`).
    Line,
    /// `/*` through `*/`.
    Block,
}

/// An Angular binding or i18n marker; the part of the name it binds is [`target`](Self::target).
///
/// Read as the compiler's `parseAttribute` tells a binding from a plain attribute.
/// Its other prefixes stay [`AttributeKind::Plain`] (`#ref`, `let-x`, `@animation`, `ref-`),
/// and so do the delimiters around an empty name (`[]`, `bind-`) or that do not close (`[(x]`).
#[derive(Debug)]
pub enum AngularAttribute<'a> {
    /// `[x]` or `bind-x`, its value read as an expression; `None` without a value, and where Angular reports an error its tokens show.
    Property(Option<ArenaBox<'a, AngularExpression<'a>>>, AngularBindingForm),
    /// `(x)` or `on-x`, its value read as an action; `None` without a value, and where Angular reports an error its tokens show.
    Event(Option<ArenaBox<'a, AngularAction<'a>>>, AngularBindingForm),
    /// `[(x)]` or `bindon-x`, its value read as an expression, as `[x]`'s.
    TwoWay(Option<ArenaBox<'a, AngularExpression<'a>>>, AngularBindingForm),
    /// `*x`: a structural directive, its value split as its microsyntax ([`AngularTemplateBinding`]);
    /// `None` without a value, and where Angular reports one.
    /// Split as written: Angular splits the value with its entities decoded, so `&#59;` is a `;` there, but not here.
    Template(Option<ArenaBox<'a, ArenaVec<'a, AngularTemplateBinding<'a>>>>),
    /// `i18n`, or `i18n-x`, which marks the attribute `x` for translation.
    I18n,
    /// Another name with `{{ }}` in its value (`title="Hi {{ name }}"`), which Angular binds:
    /// each `{{ }}`, read as in text.
    Interpolation(ArenaBox<'a, ArenaVec<'a, AngularValueInterpolation<'a>>>),
}

/// How a binding's name is written: in delimiters (`[x]`, `(x)`, `[(x)]`), or after a prefix (`bind-x`, `on-x`, `bindon-x`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngularBindingForm {
    Delimited,
    Prefixed,
}

impl AngularAttribute<'_> {
    /// The part of `name` (the attribute's) between the delimiters or after the prefix:
    /// `x` of `[(x)]`, `bind-x`, `i18n-x` and `*x`; empty for `i18n`.
    pub fn target(&self, name: Span) -> Span {
        use AngularBindingForm::{Delimited, Prefixed};
        let (start, end) = match self {
            Self::Property(_, Delimited) | Self::Event(_, Delimited) => (1, 1),
            Self::TwoWay(_, Delimited) => (2, 2),
            Self::Property(_, Prefixed) => (5, 0),
            Self::Event(_, Prefixed) => (3, 0),
            Self::TwoWay(_, Prefixed) => (7, 0),
            Self::Template(_) => (1, 0),
            Self::Interpolation(_) => (0, 0),
            Self::I18n => ((name.end - name.start).min(5), 0),
        };
        Span::new(name.start + start, name.end - end)
    }
}

/// A binding of a structural directive's microsyntax (`*ngFor="let item of items; trackBy: f"`).
///
/// Read as Angular's compiler reads it (`parseTemplateBindings`); each span inside [`Attribute::value`].
/// A key is identifiers, keywords or strings joined by `-`, as written; the `:` and the `;` or `,` after a binding are optional.
#[derive(Debug)]
pub enum AngularTemplateBinding<'a> {
    /// `key: expression as alias`, or the directive's own first (`key` `None`: `items` of `*ngIf="items"`);
    /// `expression` `None` when none follows (`*ngIf="as x"`), and `angular` its reading (`None` where Angular reports an error its tokens show).
    Expression {
        key: Option<Span>,
        expression: Option<Span>,
        angular: Option<ArenaBox<'a, AngularExpression<'a>>>,
        /// `as alias` right after it, which names it (`of items | async as list`).
        alias: Option<Span>,
    },
    /// `let name` / `let name = value`.
    Let { name: Span, value: Option<Span> },
    /// `key as alias` (`index as i`).
    As { key: Span, alias: Span },
}

/// A Vue directive name split into its parts, each a span inside [`Attribute::name`].
///
/// Malformed names (`v-` alone, an unclosed `[`) stay [`AttributeKind::Plain`].
#[derive(Debug)]
pub struct VueDirective<'a> {
    /// The name after `v-` (`if`, `bind`), or the shorthand (`:` / `@` / `#` / `.`).
    pub name: Span,
    pub argument: Option<VueArgument>,
    /// Without the dots.
    /// Always empty for slots (`#a.b` / `v-slot:a.b`): Vue reads the dots as part of the argument,
    /// and drops them without one (`v-slot.a`, `#.a`).
    pub modifiers: ArenaVec<'a, Span>,
    /// `v-for`'s value, split; `None` for another directive, a `v-for` without a value,
    /// or a value Vue does not read as `aliases in source`.
    pub for_expression: Option<ArenaBox<'a, VueFor>>,
}

/// `v-for`'s value split as Vue's `parseForExpression` does, each part trimmed, spans inside [`Attribute::value`].
///
/// Split as written: Vue splits the value with its entities decoded, so `&#44;` is a comma there, but not here.
#[derive(Clone, Copy, Debug)]
pub struct VueFor {
    /// What comes before the operator, without the parens around it (`item, index` of `(item, index) in items`).
    pub aliases: Span,
    /// The aliases Vue reads in `aliases`, split at its last one or two commas with no `]` / `}` after them.
    /// Each is `None` when empty (`, i`).
    pub value: Option<Span>,
    pub key: Option<Span>,
    pub index: Option<Span>,
    /// `in` or `of`.
    pub operator: Span,
    pub source: Span,
}

#[derive(Clone, Copy, Debug)]
pub struct VueArgument {
    pub span: Span,
    /// `[key]`, brackets included in `span`.
    pub dynamic: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Text {
    /// The node's span without leading and trailing whitespace (HTML ASCII whitespace; NBSP is content).
    /// Empty (at the span's end) for whitespace-only text.
    pub content: Span,
    pub leading: Whitespace,
    pub trailing: Whitespace,
}

impl Text {
    pub fn is_whitespace_only(&self) -> bool {
        self.content.is_empty()
    }
}

/// A whitespace run at an edge of a [`Text`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whitespace {
    None,
    /// No line break.
    Space,
    /// Contains a line break.
    Newline,
}

#[derive(Debug)]
pub struct Interpolation<'a> {
    /// Angular's reading of the expression; `None` in Vue, and where Angular reports an error its tokens show.
    pub angular: Option<ArenaBox<'a, AngularExpression<'a>>>,
}

impl Interpolation<'_> {
    /// Between `{{` and `}}`, of an interpolation node's `span`.
    pub fn expression(span: Span) -> Span {
        Span::new(span.start + 2, span.end - 2)
    }
}

/// An Angular expression (`{{ }}`'s, a binding's value, a microsyntax's, a block parameter's, `@let`'s), as its compiler reads it (`parsePipe`).
///
/// The pipes at its root split off, and the comment it ends in; each span is from the first token to the last.
/// Read as written: Angular reads it with its character references decoded, so `&quot;` is a `"` there, but not here.
#[derive(Debug)]
pub struct AngularExpression<'a> {
    /// The code before the first pipe at the root, and before the comment.
    /// A pipe not at the root stays in it: in brackets ([`AngularCode::nested`]), a template literal's `${}`, a conditional's branch (`a ? b : c | p` is `a ? b : (c | p)`).
    pub code: AngularCode<'a>,
    pub pipes: ArenaVec<'a, AngularPipe<'a>>,
    /// `//` to the end, its trailing whitespace left out: Angular reads no code past it, line breaks included.
    pub comment: Option<Span>,
}

/// A `{{ }}` in an attribute's value ([`AngularAttribute::Interpolation`]).
#[derive(Debug)]
pub struct AngularValueInterpolation<'a> {
    /// Between `{{` and `}}`.
    pub expression: Span,
    /// Angular's reading of it; `None` where it reports an error its tokens show.
    pub angular: Option<ArenaBox<'a, AngularExpression<'a>>>,
}

/// An Angular action (an event binding's value), as its compiler reads it (`parseAction`):
/// its statements, between the `;` at the root, and the comment it ends in. Read as written, as [`AngularExpression`].
#[derive(Debug)]
pub struct AngularAction<'a> {
    /// Empty ones left out (`a;;b`, a trailing `;`), which Angular reads as none.
    pub statements: ArenaVec<'a, AngularCode<'a>>,
    /// `//` to the end, its trailing whitespace left out.
    pub comment: Option<Span>,
}

/// `| name: argument : argument` of an [`AngularExpression`].
#[derive(Debug)]
pub struct AngularPipe<'a> {
    pub name: Span,
    pub arguments: ArenaVec<'a, AngularCode<'a>>,
}

/// A piece of code: an [`AngularExpression`]'s code or a pipe's argument, or an [`AngularAction`]'s statement.
#[derive(Debug)]
pub struct AngularCode<'a> {
    pub span: Span,
    /// The expressions with pipes below its root, outermost ones, in order:
    /// in parens (`(a | p).b`), an argument (`f(a | p)`), an array's element, an object's value, an index (`a[b | p]`),
    /// a spread's (`[...a | p]`).
    /// Empty for a statement, which holds no pipe, and where a conditional's branch holds one (`(a ? b : c | p)`).
    pub nested: ArenaVec<'a, AngularNestedPipe<'a>>,
}

/// An expression with pipes below the root of an [`AngularCode`], which Angular reads as a whole (`parsePipe`).
#[derive(Debug)]
pub struct AngularNestedPipe<'a> {
    /// What it takes the place of: its parens too where Angular needs them (`(a | p).b`), the element otherwise (`a | p` of `f(a | p)`).
    /// Parens that are all of an argument, an index or an array's element (`f((a | p))`, `[(a | p)]`) are not part of it:
    /// Angular reads the pipe there without them too (an object's value keeps them, as Prettier does: `{a: (b | p)}`, and a spread's, as written: `[...(a | p)]`).
    pub span: Span,
    /// Its parens are part of `span`.
    pub parens: bool,
    pub expression: ArenaBox<'a, AngularExpression<'a>>,
}

#[derive(Clone, Copy, Debug)]
pub struct Comment {
    /// Between `<!--` and `-->`, or the bogus comment's data.
    pub content: Span,
    /// `<!x>` / `<?x>`: not a real comment, printed verbatim.
    pub bogus: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ConditionalComment {
    /// Between `[if` and `]`.
    pub condition: Span,
    /// Between `]>` and `<![endif]`.
    pub content: Span,
    /// `content` parses on its own; otherwise there are no children.
    pub parsed: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ConditionalStart {
    /// Between `[if` and `]`.
    pub condition: Span,
}

#[derive(Debug)]
pub struct AngularBlock<'a> {
    /// After `@`, as written (`if`, `else if`, `else   if`).
    pub name: Span,
    /// The name as Angular's compiler reads it.
    pub kind: AngularBlockKind,
    /// Between the parentheses, split at `;` outside quotes and parentheses.
    /// Empty without parentheses.
    pub parameters: ArenaVec<'a, AngularBlockParameter<'a>>,
    /// From `@` through the `{`, or through the parameters (or `;`) for a block without a body.
    pub open: Span,
    /// The `}`; `None` for a block without a body
    /// (`@case (a)` right before another case, `@default never;`).
    pub close: Option<Span>,
    /// Angular's compiler reads it as one of the blocks of the primary block before it (`findConnectedBlocks`),
    /// past comments and what it reads as whitespace (`&nbsp;` too): `@if (a) {} @else {}`'s `@else`.
    /// No validity check: a second `@else` is connected (the compiler reports it),
    /// and so are blocks in one the compiler drops (a stray `@else`, `@switch`'s child that is no case).
    pub connected: bool,
}

/// An Angular block's name, as its compiler reads it: the words of `else if` and `default never` are apart by
/// whitespace that its `/^else[^\S\r\n]+if/` takes (NBSP too), not a line break or U+000E–U+001F.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngularBlockKind {
    If,
    ElseIf,
    Else,
    For,
    Empty,
    Switch,
    Case,
    Default,
    /// `default never`, which may go without a body (`@default never;`; then [`AngularBlock::close`] is `None`).
    DefaultNever,
    Defer,
    Placeholder,
    Loading,
    Error,
    Boundary,
    Content,
    /// A name it reports (`@iffy`, `@else⏎if`, `@else iffy`; DIVERGENCES.md#block-names-read-by-prefix).
    Unknown,
}

impl AngularBlockKind {
    /// Every kind but [`Unknown`](Self::Unknown).
    pub const KNOWN: [Self; 15] = [
        Self::If,
        Self::ElseIf,
        Self::Else,
        Self::For,
        Self::Empty,
        Self::Switch,
        Self::Case,
        Self::Default,
        Self::DefaultNever,
        Self::Defer,
        Self::Placeholder,
        Self::Loading,
        Self::Error,
        Self::Boundary,
        Self::Content,
    ];

    /// The name with one space between its words; `None` for [`Unknown`](Self::Unknown).
    pub fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::If => "if",
            Self::ElseIf => "else if",
            Self::Else => "else",
            Self::For => "for",
            Self::Empty => "empty",
            Self::Switch => "switch",
            Self::Case => "case",
            Self::Default => "default",
            Self::DefaultNever => "default never",
            Self::Defer => "defer",
            Self::Placeholder => "placeholder",
            Self::Loading => "loading",
            Self::Error => "error",
            Self::Boundary => "boundary",
            Self::Content => "content",
            Self::Unknown => return None,
        })
    }
}

#[derive(Debug)]
pub struct AngularBlockParameter<'a> {
    /// Trimmed.
    pub span: Span,
    pub kind: AngularBlockParameterKind<'a>,
}

/// A parameter of `@for`, `@if`, `@else if` or `@defer`, split as Angular's compiler reads it.
///
/// By `parseForLoopParameters`, `parseConditionalBlockParameters` and `parsePrimaryTriggers`,
/// each part trimmed and inside [`AngularBlockParameter::span`].
///
/// [`Plain`](Self::Plain) for the other blocks' parameters, the first of `@if`, and a shape the compiler reports;
/// the checks it makes of the names (`$index`, duplicates, a trigger's) are not repeated.
///
/// Each `angular` is Angular's reading of the expression; `None` where it reports an error its tokens show.
#[derive(Debug)]
pub enum AngularBlockParameterKind<'a> {
    /// All of it: the expression of the first of `@if`, `@else if`, `@switch` and `@case`, with its reading;
    /// no reading for another block's (`@defer`'s `hydrate never`, `@placeholder`'s `minimum 1s`) and a shape the compiler reports.
    Plain(Option<ArenaBox<'a, AngularExpression<'a>>>),
    /// `@for`'s first: `item of expression`, inside the parentheses Angular strips (`(item of items)`).
    ForOf { item: Span, expression: Span, angular: Option<ArenaBox<'a, AngularExpression<'a>>> },
    /// `@for`'s `track expression`.
    Track { expression: Span, angular: Option<ArenaBox<'a, AngularExpression<'a>>> },
    /// `@for`'s `let name = variable, …`.
    Let(ArenaVec<'a, AngularLetVariable>),
    /// `@if`'s and `@else if`'s `as alias`.
    As { alias: Span },
    /// `@defer`'s `when expression`, `prefix` its `prefetch` or `hydrate` (`prefetch when a`).
    When {
        prefix: Option<Span>,
        keyword: Span,
        expression: Span,
        angular: Option<ArenaBox<'a, AngularExpression<'a>>>,
    },
    /// `@defer`'s `on trigger, …`, `prefix` its `prefetch` or `hydrate` (`hydrate on idle`).
    /// The triggers split as `OnTriggerParser` splits them, on its expression lexer's tokens.
    On { prefix: Option<Span>, keyword: Span, triggers: ArenaVec<'a, AngularDeferTrigger<'a>> },
}

/// `viewport({ rootMargin: '10px' })` of `@defer`'s `on idle, viewport({ rootMargin: '10px' })`.
#[derive(Debug)]
pub struct AngularDeferTrigger<'a> {
    pub name: Span,
    /// Inside the parentheses, split at the commas outside a `()`, `[]` or `{}`, each from its first token to its last;
    /// `None` without parentheses.
    pub parameters: Option<ArenaVec<'a, Span>>,
    /// The first parameter of `viewport` when it is an object (`createViewportTrigger`), as Angular reads it.
    pub options: Option<ArenaBox<'a, AngularExpression<'a>>>,
}

/// `i = $index` of `@for`'s `let i = $index, e = $even`.
#[derive(Clone, Copy, Debug)]
pub struct AngularLetVariable {
    pub name: Span,
    pub value: Span,
}

#[derive(Debug)]
pub struct AngularLetDeclaration<'a> {
    /// After `@let` and whitespace; empty when none is written (`@let = 1;`).
    pub name: Span,
    /// Between `=` and `;`, trimmed.
    pub value: Span,
    /// Angular's reading of the value; `None` where it reports an error its tokens show.
    pub angular: Option<ArenaBox<'a, AngularExpression<'a>>>,
}

/// The whitespace between the cases is no node, as in Angular's AST;
/// at the start of a case it is text, which Angular's lexer skips.
#[derive(Clone, Copy, Debug)]
pub struct AngularIcu {
    /// Before the first `,`, trimmed (`n`).
    pub expression: Span,
    /// Between the `,`s, trimmed (`plural`, `select`).
    pub type_name: Span,
}

#[derive(Clone, Copy, Debug)]
pub struct AngularIcuCase {
    /// Before the `{`, trimmed (`=0`, `other`).
    pub value: Span,
    /// The offset of its `{`; the `}` ends the node's span.
    pub open: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct AstroFrontmatter {
    /// Between the fences.
    pub code: Span,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AstroExpression {
    /// The JS between the braces, a template literal value's with its backticks, a spread's after its `...`;
    /// the node's chunks are holes in it.
    /// A spread's comments before the `...` are between the `{` and it (`{/* c */ ...a}`).
    pub code: Span,
    pub kind: AstroExpressionKind,
    /// A spread's (`{...a}`), its code the argument: an attribute's ([`AttributeKind::AstroSpread`]),
    /// or a child's (`{...items}`), which Astro's compiler renders as the argument's value.
    pub spread: bool,
}

/// What an Astro expression holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AstroExpressionKind {
    /// JS, its markup at chunks (`{a && <b/>}`).
    /// `top_level_comma`: a `,` in no bracket, template literal or chunk (`{a, b}`), a sequence's,
    /// which reads as more than one value where Astro's compiler puts the code in a call's arguments (`$$addAttribute(a, b, "x")`);
    /// a type argument or parameter list's too, which the lexer does not tell from comparisons (`f<A, B>()`, `<T,>(x: T) => x`).
    Code { top_level_comma: bool },
    /// Markup up to the `}`, as Astro's compiler reads a `{` whitespace, JS comments and `<` follow where children go:
    /// `{<a/> && b}` is an `a` and the text ` && b`, one chunk; what is before it, and the whitespace after it, in `code`.
    Markup,
    /// No code, only whitespace and comments (`{}`, `{/* c */}`), which renders nothing.
    Empty,
}

impl Default for AstroExpressionKind {
    fn default() -> Self {
        Self::Code { top_level_comma: false }
    }
}

/// A Svelte attribute's parts ([`AttributeKind::Svelte`]).
#[derive(Debug)]
pub struct SvelteAttribute<'a> {
    pub directive: Option<SvelteDirective<'a>>,
    /// Each `{}` in the value, in order: all of an unquoted one that is a `{}` only ([`Quote::Brace`]).
    pub expressions: ArenaVec<'a, SvelteExpression>,
}

/// `kind:name|modifier|modifier`, each a span inside [`Attribute::name`].
#[derive(Debug)]
pub struct SvelteDirective<'a> {
    pub kind: SvelteDirectiveKind,
    /// Between the `:` and the first `|`.
    pub name: Span,
    /// Without the `|`s.
    pub modifiers: ArenaVec<'a, Span>,
}

/// The prefix before a directive's `:`, as Svelte's compiler reads it (`get_directive_type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvelteDirectiveKind {
    Animate,
    Bind,
    Class,
    Let,
    On,
    Style,
    /// `in:`, `out:` or `transition:`.
    Transition,
    Use,
}

/// A `{}` of a Svelte value.
#[derive(Clone, Copy, Debug)]
pub struct SvelteExpression {
    /// `{` through `}`.
    pub span: Span,
    /// Between the braces, without the whitespace at its edges (comments kept).
    pub code: Span,
}

/// A Svelte attribute in braces ([`AttributeKind::SvelteBraced`]).
#[derive(Clone, Copy, Debug)]
pub struct SvelteBraced {
    pub kind: SvelteBracedKind,
    /// The identifier of a shorthand, a spread's argument after its `...`, `{@attach}`'s expression; trimmed.
    pub code: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvelteBracedKind {
    /// `{a}`, for `a={a}`.
    Shorthand,
    /// `{...a}`.
    Spread,
    /// `{@attach a}`.
    Attach,
}

/// A Svelte tag ([`NodeKind::SvelteTag`]).
#[derive(Clone, Copy, Debug)]
pub struct SvelteTag {
    pub kind: SvelteTagKind,
    /// Without the whitespace at its edges (comments kept): the expression after the keyword, `{@debug}`'s identifiers (empty for none),
    /// or the declaration Svelte reads (`let a = 1`, its `;` too; `{@const}`'s after its `@`, `const a = b`).
    pub code: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvelteTagKind {
    /// `{a}`.
    Expression,
    /// `{@html a}`.
    Html,
    /// `{@render a()}`.
    Render,
    /// `{@debug a, b}`, `{@debug}`.
    Debug,
    /// `{@const pattern = value}`, each trimmed, inside [`SvelteTag::code`] (`const pattern = value`).
    Const { pattern: Span, value: Span },
    /// `{let a = 1}`, `{const a = 1}`.
    Declaration,
}

/// A Svelte block ([`NodeKind::SvelteBlock`]).
#[derive(Clone, Copy, Debug)]
pub struct SvelteBlock {
    pub kind: SvelteBlockKind,
    /// The closing tag, `{` through `}` (`{/if}`).
    pub close: Span,
}

/// A Svelte block's keyword (`if` of `{#if a}` and `{/if}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvelteBlockKind {
    If,
    Each,
    Await,
    Key,
    Snippet,
}

impl SvelteBlockKind {
    pub const ALL: [Self; 5] = [Self::If, Self::Each, Self::Await, Self::Key, Self::Snippet];

    /// The keyword after `{#` and `{/`.
    pub fn name(self) -> &'static str {
        match self {
            Self::If => "if",
            Self::Each => "each",
            Self::Await => "await",
            Self::Key => "key",
            Self::Snippet => "snippet",
        }
    }
}

/// A branch of a Svelte block ([`NodeKind::SvelteBranch`]).
#[derive(Debug)]
pub struct SvelteBranch {
    pub kind: SvelteBranchKind,
    /// The opening tag, `{` through `}` (`{#if a}`, `{:else}`).
    pub open: Span,
}

/// What a branch's opening tag says, each part trimmed (comments kept).
#[derive(Clone, Copy, Debug)]
pub enum SvelteBranchKind {
    /// `{#if test}`.
    If {
        test: Span,
    },
    /// `{:else if test}`.
    ElseIf {
        test: Span,
    },
    /// `{:else}`, an `{#if}`'s or an `{#each}`'s.
    Else,
    Each(SvelteEach),
    /// `{#await expression}`, or the first branch `then` or `catch` names (`{#await p then v}`).
    Await {
        expression: Span,
        branch: Option<SvelteAwaitBranch>,
    },
    /// `{:then pattern}`, `{:then}`.
    Then {
        pattern: Option<Span>,
    },
    /// `{:catch pattern}`, `{:catch}`.
    Catch {
        pattern: Option<Span>,
    },
    /// `{#key expression}`.
    Key {
        expression: Span,
    },
    /// `{#snippet name<type_parameters>(parameters)}`, the brackets left out.
    Snippet {
        name: Span,
        type_parameters: Option<Span>,
        parameters: Span,
    },
}

/// `{#each expression as pattern, index (key)}`, split as Svelte's compiler reads it.
#[derive(Clone, Copy, Debug)]
pub struct SvelteEach {
    pub expression: Span,
    /// After `as`, its type annotation too (`item: T`); `None` without `as` (`{#each xs, i}`).
    pub pattern: Option<Span>,
    pub index: Option<Span>,
    /// Inside its parentheses.
    pub key: Option<Span>,
}

/// `then v` of `{#await p then v}`.
#[derive(Clone, Copy, Debug)]
pub struct SvelteAwaitBranch {
    /// `catch` rather than `then`.
    pub catch: bool,
    pub pattern: Option<Span>,
}

#[derive(Clone, Copy, Debug)]
pub struct DocType {
    /// After `<!doctype`, trimmed (`html`).
    pub value: Span,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(size_of::<Node<'static>>() == 40);
    assert!(size_of::<NodeKind<'static>>() == 16);
    assert!(size_of::<Element<'static>>() == 96);
    assert!(size_of::<Attribute<'static>>() == 40);
};
