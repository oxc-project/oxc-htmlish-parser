//! Parser entry point.
//!
//! One pass over the bytes builds the tree directly; there is no token stream.
//! Tree construction is limited to the tag table (`tags.rs`):
//! void elements, raw text, implicit closing, what `head` holds.

use memchr::{memchr, memmem};

use oxc_allocator::{Allocator, ArenaVec};

use crate::{
    ast::*,
    diagnostic::{Diagnostic, DiagnosticKind},
    span::{Span, span},
};
use astro::Chunk;
use js::{
    Lexed, is_identifier_part as is_js_identifier_part,
    is_identifier_start as is_js_identifier_start,
};
use tags::Tag;

mod angular;
mod astro;
mod element;
pub mod js;
mod markup;
mod svelte;
mod tags;
mod text;
mod vue;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Html,
    /// HTML an XML parser may read (`.xhtml`): `/>` closes every element, as in XML.
    Xhtml,
    /// A Vue SFC.
    /// A file with a root `<html>` or `<!doctype html>` is read with HTML rules instead
    /// (`{{ }}` and directives are still Vue).
    Vue,
    /// An Angular template.
    /// HTML with `{{ }}`, control flow blocks (`@if (a) { … }`), `@let`, ICU expressions (`{n, plural, =0 {none}}`),
    /// and `/>` closing any element.
    /// Start-tag comments (`//` and `/* */`) sit among the attributes;
    /// binding names, a structural directive's microsyntax and a value's `{{ }}` are read as its compiler reads them.
    Angular,
    /// An Astro component, as its compiler reads it: a tag name and an end tag match as written, nothing closes implicitly,
    /// an element its end tag does not close is an error, and `/>` closes any element.
    /// The frontmatter (`---` … `---`) is the first node; `script`, `style` and an element with `is:raw` hold raw text.
    /// Expressions (`{…}`) end where a JS lexer says, their markup parsed as children;
    /// fragments (`<>`), start-tag comments (`//` and `/* */`) and type arguments (`<C<T>>`) are read as JSX reads them.
    Astro,
    /// A Svelte component, as its compiler reads it: a tag name and an end tag match as written, an element left open is an error,
    /// `/>` closes any element, and a direct parent closes implicitly by Svelte's own table.
    /// Every `<` starts markup and every `{` a tag (`{a}`, `{@html a}`, `{#if a}`), in text, in attribute values and in a `textarea`;
    /// its JS ends where the JS lexer says, its parts split as its compiler splits them (`{#each xs as x, i (x.id)}`).
    /// A root `script` and `style` hold raw text, closed as its compiler closes them.
    Svelte,
}

pub struct Parser<'a> {
    allocator: &'a Allocator,
    source: &'a str,
    dialect: Dialect,
    html_raw_text: bool,
    options: ParserOptions,
}

/// What the caller tells the parser besides the dialect.
#[derive(Clone, Copy, Debug, Default)]
pub struct ParserOptions {
    /// The caller's test for its placeholder of a template expression, which may name a tag
    /// (html-in-js's `${}`: `<${Tag}>…</${Tag}>`).
    /// Such an element written `/>` closes there, as htm reads a component,
    /// and an end tag named by one closes the innermost element named by one: the expressions are not known here.
    pub template_placeholder: Option<fn(&str) -> bool>,
}

impl<'a> Parser<'a> {
    pub fn new(allocator: &'a Allocator, source: &'a str, dialect: Dialect) -> Self {
        Self { allocator, source, dialect, html_raw_text: false, options: ParserOptions::default() }
    }

    #[must_use]
    pub fn with_options(mut self, options: ParserOptions) -> Self {
        self.options = options;
        self
    }

    /// In [HTML](Dialect::Html), read raw text as a browser with scripting enabled does.
    /// `iframe`, `xmp`, `noembed`, `noframes` and `noscript` hold text up to their end tag,
    /// and `plaintext` up to the end of the file. By default they hold markup for formatting.
    #[must_use]
    pub fn with_html_raw_text(mut self) -> Self {
        self.html_raw_text = true;
        self
    }

    /// Front matter is not handled here (callers strip it), but Astro's, which is a node.
    ///
    /// # Errors
    ///
    /// The first broken structure (see [`DiagnosticKind`]); there is no recovery.
    pub fn parse(self) -> Result<Root<'a>, Diagnostic> {
        if u32::try_from(self.source.len()).is_err() {
            return Err(Diagnostic::new(DiagnosticKind::SourceTooLong, Span::empty(0)));
        }
        let mut rules = match self.dialect {
            Dialect::Html => Rules { html_raw_text: self.html_raw_text, ..Rules::HTML },
            Dialect::Xhtml => Rules::XHTML,
            Dialect::Vue => Rules::VUE,
            Dialect::Angular => Rules::ANGULAR,
            Dialect::Astro => Rules::ASTRO,
            Dialect::Svelte => Rules::SVELTE,
        };
        // About one node per 16 bytes: the median of 994 real-world HTML and Angular templates (vscode, mdn-content, ecosystem-ci).
        // Vue SFCs are sparser (a `<script>` is one text node); reserving too much costs less than growing in the arena.
        let mut nodes = ArenaVec::with_capacity_in(self.source.len() / 16 + 1, &self.allocator);
        nodes.push(Node {
            kind: NodeKind::Document,
            span: span(0, self.source.len()),
            parent: None,
            next: None,
            first_child: None,
            last_child: None,
        });
        loop {
            let mut builder = Builder::new(self.allocator, self.source, rules, self.options, nodes);
            match builder.run() {
                Ok(()) => {
                    let mut nodes = builder.nodes;
                    if rules.angular {
                        angular::connect_blocks(&mut nodes, self.source);
                    }
                    let mut root = Root {
                        nodes,
                        vue: VueRoot { sfc: rules.sfc },
                        svelte: SvelteRoot::default(),
                    };
                    if rules.svelte {
                        root.svelte = svelte::read_root(&root, self.source);
                    }
                    return Ok(root);
                }
                Err(Stop::Error(diagnostic)) => return Err(diagnostic.within(self.source)),
                Err(Stop::Html) => {
                    // Start over in the same buffer, keeping only the document node
                    nodes = builder.nodes;
                    nodes.truncate(1);
                    nodes[0].first_child = None;
                    nodes[0].last_child = None;
                    rules = Rules::VUE_HTML;
                }
            }
        }
    }
}

/// What a dialect switches on.
#[derive(Clone, Copy)]
struct Rules {
    /// `angular-html-parser`'s reading of tags rather than Vue's:
    /// case-insensitive tag table limited to the HTML namespace, implicit closing.
    html: bool,
    /// The HTML tokenizer's raw text elements (DIVERGENCES.md#raw-text-elements-that-hold-markup).
    html_raw_text: bool,
    /// With `html`: WHATWG's optional end tags, which close through the ancestors whose end tag may go too
    /// (browsers build the page from the source);
    /// otherwise Angular's table, against the direct parent only (Angular's compiler builds it).
    whatwg: bool,
    /// `{{ }}` and directive names.
    vue: bool,
    /// A Vue SFC, read by Vue's SFC tokenizer: root elements are SFC blocks (raw text unless `<template>` in HTML);
    /// a quote may open an attribute name or sit in a directive name, `</` ends a start tag,
    /// and RCDATA reads `{{ }}` as that tokenizer does.
    sfc: bool,
    /// `{{ }}` (closed outside quotes), control flow blocks, `@let` and ICU expressions, and Angular's lexer in tags:
    /// its whitespace (VT, U+000E–U+001F, NBSP), namespace prefixes,
    /// whitespace around a raw text element's end tag name,
    /// `=` and a start-tag comment ending an unquoted value, `=` opening a nameless attribute,
    /// a `[` attribute name running while its brackets are open (`[class.[&>svg]:w-4]`), and binding names.
    angular: bool,
    /// Astro's compiler's reading ([`Dialect::Astro`]): the frontmatter, expressions, JSX's fragments, start-tag comments and type arguments, `is:raw`,
    /// raw text closed at `</name` with anything after it, its attribute names and values, and `<?` as text.
    astro: bool,
    /// Svelte's compiler's reading ([`Dialect::Svelte`]): its tags, blocks and attributes, its tag table and raw text.
    svelte: bool,
    /// An end tag matches a start tag's name as written, as Astro's and Svelte's compilers match them; otherwise case-insensitively.
    exact_end_tags: bool,
    /// An element left open at the end is an error, as Astro's and Svelte's compilers report it (`<p>a`).
    unclosed_element_error: bool,
    /// A comment may be one of the IE conditional ones Prettier recognizes; Svelte's compiler reads every comment alike.
    conditional_comments: bool,
    /// A void element's end tag (`</br>`) is text, as Vue and Astro drop it (DIVERGENCES.md#void-element-end-tags).
    void_end_tag_text: bool,
    /// `<!-->` and `<!--->` are empty comments, as in the HTML tokenizer;
    /// otherwise they read on to `-->`, as Angular's and Astro's compilers read them.
    abrupt_empty_comment: bool,
    /// A `<script` after `<!--` in a script hides the next `</script>`, as in the HTML tokenizer (DIVERGENCES.md#script-data-escapes);
    /// otherwise a script ends at its first end tag, as Angular's and Astro's compilers read it.
    script_escapes: bool,
    /// Whitespace may come before an end tag's name (`</ div>`), as Vue's and Angular's compilers read it;
    /// otherwise `</` and whitespace open a bogus comment, as in the HTML tokenizer.
    end_tag_whitespace: bool,
    /// A comment closes at `--!>` too, as in the HTML tokenizer; otherwise at `-->` only, as Vue's and Angular's compilers read it.
    bang_comment_end: bool,
    /// `/>` closes every element (Prettier's `canSelfClose`); otherwise only void and foreign ones, as in browsers.
    self_close_any: bool,
    /// `<//>` closes the innermost element (Prettier's `allowHtmComponentClosingTags`).
    htm_closing: bool,
}

impl Rules {
    const HTML: Self = Self {
        html: true,
        html_raw_text: false,
        whatwg: true,
        vue: false,
        sfc: false,
        angular: false,
        astro: false,
        svelte: false,
        exact_end_tags: false,
        unclosed_element_error: false,
        conditional_comments: true,
        void_end_tag_text: false,
        abrupt_empty_comment: true,
        script_escapes: true,
        self_close_any: false,
        htm_closing: true,
        end_tag_whitespace: false,
        bang_comment_end: true,
    };

    const VUE: Self = Self {
        html: false,
        html_raw_text: false,
        whatwg: false,
        vue: true,
        sfc: true,
        angular: false,
        astro: false,
        svelte: false,
        exact_end_tags: false,
        unclosed_element_error: false,
        conditional_comments: true,
        void_end_tag_text: true,
        abrupt_empty_comment: true,
        script_escapes: true,
        self_close_any: true,
        htm_closing: false,
        end_tag_whitespace: true,
        bang_comment_end: false,
    };

    const XHTML: Self = Self { self_close_any: true, ..Self::HTML };

    /// A Vue file that turned out to be an HTML page.
    const VUE_HTML: Self = Self { vue: true, ..Self::HTML };

    /// Angular's compiler rejects `<div/>`, but no valid template depends on reading it otherwise.
    const ANGULAR: Self = Self {
        whatwg: false,
        angular: true,
        abrupt_empty_comment: false,
        script_escapes: false,
        self_close_any: true,
        htm_closing: false,
        end_tag_whitespace: true,
        bang_comment_end: false,
        ..Self::HTML
    };

    /// `</ div>` closes as in Vue; a comment closes at `-->` only.
    /// Its text, markup and raw text are read in `astro/`, which does what `void_end_tag_text`, `script_escapes` and `end_tag_whitespace` say
    /// on its own, reading none of them.
    const ASTRO: Self = Self {
        html: false,
        whatwg: false,
        astro: true,
        exact_end_tags: true,
        unclosed_element_error: true,
        void_end_tag_text: true,
        abrupt_empty_comment: false,
        script_escapes: false,
        self_close_any: true,
        htm_closing: false,
        end_tag_whitespace: true,
        bang_comment_end: false,
        ..Self::HTML
    };

    /// A comment closes at `-->` only, and `</` takes no whitespace before the name.
    const SVELTE: Self = Self {
        html: false,
        whatwg: false,
        svelte: true,
        exact_end_tags: true,
        unclosed_element_error: true,
        conditional_comments: false,
        abrupt_empty_comment: false,
        script_escapes: false,
        self_close_any: true,
        htm_closing: false,
        bang_comment_end: false,
        ..Self::HTML
    };
}

/// What the content at the bottom of the stack inherits;
/// a conditional comment's content starts where the comment is.
#[derive(Clone, Copy)]
struct Context {
    namespace: Namespace,
    v_pre: bool,
    /// Inside an Angular ICU case: `}` closes it, and blocks and `@let` do not start.
    icu: bool,
    /// Angular: in the HTML namespace under a prefix that names none (`<x:g>`, `<html:p>`),
    /// which its compiler gives the descendants too (`:x:p`): the tag table applies to no name.
    prefixed: bool,
    /// Angular: under an element with `ngNonBindable`, which its compiler reads as its `NonBindableVisitor` does:
    /// blocks, `@let` and `{{ }}` as text, attributes as plain ones.
    non_bindable: bool,
    /// Astro: under a `math`, where its compiler reads braces as text.
    math: bool,
}

impl Context {
    const ROOT: Self = Self {
        namespace: Namespace::Html,
        v_pre: false,
        icu: false,
        prefixed: false,
        non_bindable: false,
        math: false,
    };
}

enum Stop {
    Error(Diagnostic),
    /// A Vue file turned out to be an HTML page; parse again with HTML rules.
    Html,
}

type PResult<T> = Result<T, Stop>;

fn error<T>(kind: DiagnosticKind, span: Span) -> PResult<T> {
    Err(Stop::Error(Diagnostic::new(kind, span)))
}

/// Where a tag name ends, as in the HTML tokenizer: quotes, `<` and `=` are part of it.
fn is_tag_name_end(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'>' | b'/')
}

/// Where an attribute name ends, past its first character and whitespace: as a tag name, at `=`, or at a quote (an error then).
fn ends_attribute_name(b: u8) -> bool {
    matches!(b, b'>' | b'/' | b'=' | b'"' | b'\'')
}

impl Builder<'_> {
    /// `[from, to)` without ASCII whitespace at its edges; empty at `to` for whitespace only.
    fn trimmed(&self, from: usize, to: usize) -> Span {
        let (lead, trail) = trim(&self.bytes[from..to]);
        span(from + lead, from + lead.max(trail))
    }
}

/// JS's `\s` and `trim()`: Unicode's White_Space without U+0085, and U+FEFF.
fn is_js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// Past the JS whitespace at `from`.
fn skip_js_space(s: &str, from: usize) -> usize {
    s.len() - s[from..].trim_start_matches(is_js_space).len()
}

/// `range` of `s` without JS whitespace at its edges.
fn trim_js(s: &str, (start, end): (usize, usize)) -> (usize, usize) {
    let part = &s[start..end];
    let lead = part.len() - part.trim_start_matches(is_js_space).len();
    let trail = part.trim_end_matches(is_js_space).len();
    (start + lead, start + lead.max(trail))
}

/// The quote a value opened with `q` (`"` or `'`) is in.
fn quote(q: u8) -> Quote {
    if q == b'"' { Quote::Double } else { Quote::Single }
}

/// A letter, digit, `_` or `$`: what an Angular expression's identifier holds.
fn is_identifier_part(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$')
}

/// `<` followed by a letter, `/`, `!` or `?` at `at`: a tag, a comment, a declaration or a processing instruction starts
/// (Angular's `_isTagStart`).
fn is_tag_start(bytes: &[u8], at: usize) -> bool {
    bytes[at] == b'<'
        && bytes
            .get(at + 1)
            .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!' | b'?'))
}

/// Where the leading ASCII whitespace of `bytes` ends and the trailing one starts.
/// For whitespace-only input they cross (`(len, 0)`): the content is `lead..lead.max(trail)`.
fn trim(bytes: &[u8]) -> (usize, usize) {
    (bytes.len() - bytes.trim_ascii_start().len(), bytes.trim_ascii_end().len())
}

/// An element (or an Angular block or ICU) whose end has not been seen yet.
/// What a `}` closes ([`Open::braced`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Braced {
    /// An element, closed by its end tag.
    No,
    /// A block, an ICU expression or one of its cases, the node at [`Open::id`].
    Node,
    /// A block under `ngNonBindable`, read as text from the offset: no node of its own, [`Open::id`] its parent.
    Text(usize),
    /// A Svelte block's branch, the node at [`Open::id`], closed by the next branch's tag or the block's `{/…}`;
    /// the block itself, below it, is [`Braced::Node`].
    SvelteBranch,
}

struct Open<'a> {
    id: NodeId,
    /// The tag name as written, for matching end tags; empty for a braced one.
    name: &'a str,
    /// What `}` closes, and no end tag: a block, an ICU expression or one of its cases.
    braced: Braced,
    tag: Tag,
    /// The element may go without an end tag when its parent's closes it
    /// (closed by its parent, or a `/>` HTML ignored: `<my-el />`, closed as in browsers).
    omittable: bool,
    /// The nearest entry at or below this one that implicit closing (`start_tag`) checks:
    /// with `whatwg`, it passes an omittable one no start tag closes (`<my-el />`).
    look: Option<usize>,
    /// What the element's children inherit.
    context: Context,
}

struct Builder<'a> {
    allocator: &'a Allocator,
    source: &'a str,
    /// The source up to where the current parse stops.
    bytes: &'a [u8],
    rules: Rules,
    options: ParserOptions,
    /// What the bottom of the stack inherits, and where its nodes go.
    base: Context,
    base_parent: NodeId,
    pos: usize,
    stack: Vec<Open<'a>>,
    nodes: ArenaVec<'a, Node<'a>>,
}

impl<'a> Builder<'a> {
    /// `nodes` holds the document node.
    fn new(
        allocator: &'a Allocator,
        source: &'a str,
        rules: Rules,
        options: ParserOptions,
        nodes: ArenaVec<'a, Node<'a>>,
    ) -> Self {
        Self {
            allocator,
            source,
            bytes: source.as_bytes(),
            rules,
            options,
            base: Context::ROOT,
            base_parent: NodeId::DOCUMENT,
            pos: 0,
            stack: vec![],
            nodes,
        }
    }

    fn run(&mut self) -> PResult<()> {
        if self.rules.astro {
            self.astro_children()?;
        } else if self.rules.svelte {
            while self.pos < self.bytes.len() {
                self.svelte_text()?;
                if self.pos < self.bytes.len() {
                    self.svelte_markup()?;
                }
            }
        } else {
            while self.pos < self.bytes.len() {
                // The text stops at markup, or at the end
                if !self.at_markup(self.pos) {
                    self.text(self.bytes.len(), true)?;
                    if self.pos == self.bytes.len() {
                        break;
                    }
                }
                self.markup()?;
            }
        }
        while let Some(open) = self.stack.pop() {
            let (kind, start) = match open.braced {
                // Astro's and Svelte's compilers report it (`<p>a`)
                Braced::No if self.rules.unclosed_element_error => (
                    DiagnosticKind::UnclosedElement,
                    self.nodes[open.id.index()].span.start as usize,
                ),
                Braced::No => {
                    self.close(&open, None, self.bytes.len());
                    continue;
                }
                Braced::Text(start) => (DiagnosticKind::UnclosedBlock, start),
                // A branch reports its block
                Braced::SvelteBranch => {
                    let block = self.nodes[open.id.index()].parent.expect("in its block");
                    (DiagnosticKind::UnclosedBlock, self.nodes[block.index()].span.start as usize)
                }
                Braced::Node => {
                    let node = &self.nodes[open.id.index()];
                    let kind = if matches!(
                        node.kind,
                        NodeKind::AngularBlock(_) | NodeKind::SvelteBlock(_)
                    ) {
                        DiagnosticKind::UnclosedBlock
                    } else {
                        DiagnosticKind::InvalidIcu
                    };
                    (kind, node.span.start as usize)
                }
            };
            return error(kind, span(start, start + 1));
        }
        Ok(())
    }

    /// Parses `[start, end)` as the children of `parent`, from scratch, with what the current position inherits.
    /// Returns whether it parsed; if not, nothing was added.
    fn parse_within(&mut self, parent: NodeId, start: usize, end: usize) -> bool {
        let len = self.nodes.len();
        let mut sub = self.sub(parent, start, end);
        let parsed = sub.run().is_ok();
        self.nodes = sub.nodes;
        if !parsed {
            self.nodes.truncate(len);
            let parent = &mut self.nodes[parent.index()];
            parent.first_child = None;
            parent.last_child = None;
        }
        parsed
    }

    /// A builder for `[start, end)` under `parent`, with what the current position inherits;
    /// it holds the nodes until they are moved back.
    fn sub(&mut self, parent: NodeId, start: usize, end: usize) -> Builder<'a> {
        Builder {
            allocator: self.allocator,
            source: self.source,
            bytes: &self.source.as_bytes()[..end],
            rules: self.rules,
            options: self.options,
            base: self.context(),
            base_parent: parent,
            pos: start,
            stack: vec![],
            nodes: std::mem::replace(&mut self.nodes, ArenaVec::new_in(&self.allocator)),
        }
    }

    // --- Scanning helpers
    // The hot ones inline, with their dialect-only paths split out and the dialect checks of `at_markup` kept out of line:
    // grown by those, they stop inlining

    fn byte(&self, at: usize) -> Option<u8> {
        self.bytes.get(at).copied()
    }

    /// The first offset from `at` whose byte fails `pred`.
    fn skip(&self, at: usize, mut pred: impl FnMut(u8) -> bool) -> usize {
        self.bytes[at..].iter().position(|&b| !pred(b)).map_or(self.bytes.len(), |i| at + i)
    }

    /// The length of the whitespace at `at` in a tag or a block's head, 0 for none: ASCII whitespace, as in the HTML tokenizer;
    /// in Angular also VT, U+000E–U+001F and NBSP, as its compiler reads them (DIVERGENCES.md#whitespace-in-tags).
    fn ws_len(&self, at: usize) -> usize {
        match self.byte(at) {
            Some(b) if b.is_ascii_whitespace() => 1,
            Some(0x0B | 0x0E..=0x1F) if self.rules.angular => 1,
            Some(0xC2) if self.rules.angular && self.byte(at + 1) == Some(0xA0) => 2,
            _ => 0,
        }
    }

    #[inline]
    fn skip_ws(&self, at: usize) -> usize {
        if self.rules.angular {
            self.skip_ws_angular(at)
        } else {
            self.skip(at, |b| b.is_ascii_whitespace())
        }
    }

    fn skip_ws_angular(&self, mut at: usize) -> usize {
        while let n @ 1.. = self.ws_len(at) {
            at += n;
        }
        at
    }

    /// The first offset from `at` that is whitespace or a byte `end` takes.
    #[inline]
    fn until_ws_or(&self, at: usize, end: impl Fn(u8) -> bool) -> usize {
        if self.rules.angular {
            self.until_ws_or_angular(at, end)
        } else {
            self.skip(at, |b| !b.is_ascii_whitespace() && !end(b))
        }
    }

    fn until_ws_or_angular(&self, mut at: usize, end: impl Fn(u8) -> bool) -> usize {
        while self.byte(at).is_some_and(|b| !end(b)) && self.ws_len(at) == 0 {
            at += 1;
        }
        at
    }

    #[inline]
    fn tag_name_end(&self, at: usize) -> usize {
        self.until_ws_or(at, |b| matches!(b, b'>' | b'/'))
    }

    /// Where an end tag's name starts after `</` at `start`:
    /// right there, as in the HTML tokenizer; past whitespace, as Vue's and Angular's compilers read it (DIVERGENCES.md#end-tag-after-whitespace).
    fn end_tag_name_start(&self, start: usize) -> usize {
        if self.rules.end_tag_whitespace { self.skip_ws(start + 2) } else { start + 2 }
    }

    /// The offset of `pat` in `[from, limit)`.
    fn find(&self, from: usize, limit: usize, pat: &[u8]) -> Option<usize> {
        let haystack = &self.bytes[from..limit];
        match pat {
            [b] => memchr(*b, haystack),
            _ => memmem::find(haystack, pat),
        }
        .map(|i| from + i)
    }

    fn starts_with_ci(&self, at: usize, pat: &str) -> bool {
        self.bytes[at..].get(..pat.len()).is_some_and(|b| b.eq_ignore_ascii_case(pat.as_bytes()))
    }

    // --- The JS lexer's (`js.rs`), over the bytes up to where the current parse stops

    fn js_ws_len(&self, at: usize) -> usize {
        js::ws_len(self.bytes, at)
    }

    fn skip_js_ws(&self, at: usize) -> usize {
        js::skip_ws(self.bytes, at)
    }

    fn skip_js_word(&self, at: usize) -> usize {
        js::skip_word(self.bytes, at)
    }

    fn skip_js_trivia(&self, at: usize) -> usize {
        js::skip_trivia(self.bytes, at)
    }

    fn comment_end(&self, at: usize) -> Option<usize> {
        js::comment_end(self.bytes, at)
    }

    /// The JS from `from` up to the `}` closing the `{` (or a template literal value's backtick) at `open` ([`js::lex`]);
    /// `markup`: Astro's expression node, each markup chunk becoming its child; `None` reads no markup and tracks Svelte's split words.
    fn js(&mut self, from: usize, open: usize, markup: Option<NodeId>) -> PResult<Lexed> {
        let bytes = self.bytes;
        let lexed =
            js::lex(bytes, from, bytes[open] == b'`', markup.is_none(), |at| match markup {
                Some(expression) if self.chunk_name(at).is_some() => {
                    self.chunk(expression, at, Chunk::Js).map(Some)
                }
                _ => Ok(None),
            })?;
        lexed
            .map_or_else(|| error(DiagnosticKind::UnterminatedExpression, span(open, open + 1)), Ok)
    }

    /// `<` followed by what can start markup; any other `<` is text (Astro's: [`Self::astro_at_markup`]).
    /// A void element's end tag is text with `void_end_tag_text`.
    #[inline]
    fn at_markup(&self, at: usize) -> bool {
        is_tag_start(self.bytes, at)
            && !(self.rules.void_end_tag_text
                && self.byte(at + 1) == Some(b'/')
                && self.at_void_end_tag(at))
            && !(self.rules.angular && self.at_prefix_without_name(at))
    }

    /// The end tag at `at` (`</`) closes a void element.
    #[inline(never)]
    fn at_void_end_tag(&self, at: usize) -> bool {
        self.void_end_tag(self.end_tag_name_start(at))
    }

    /// The end tag whose name starts at `name_start` closes a void element.
    fn void_end_tag(&self, name_start: usize) -> bool {
        tags::is_void(&self.source[name_start..self.tag_name_end(name_start)])
    }

    /// `name` is the caller's placeholder of a template expression ([`ParserOptions::template_placeholder`]).
    fn is_template_placeholder(&self, name: &str) -> bool {
        self.options.template_placeholder.is_some_and(|is_placeholder| is_placeholder(name))
    }

    /// What the current element's next child inherits.
    /// Where the next node goes.
    fn parent(&self) -> NodeId {
        self.stack.last().map_or(self.base_parent, |open| open.id)
    }

    fn context(&self) -> Context {
        self.stack.last().map_or(self.base, |open| open.context)
    }

    /// Whether `{{ }}` is an interpolation here.
    fn interpolates(&self) -> bool {
        (self.rules.vue || self.rules.angular) && !self.context().v_pre
    }

    fn at_sfc_root(&self) -> bool {
        self.rules.sfc && self.stack.is_empty() && self.base_parent == NodeId::DOCUMENT
    }

    /// The tag table as the dialect reads it: the one place for case and namespace policy.
    /// `html`: in the HTML namespace, and under no Angular prefix that names none ([`Context::prefixed`]);
    /// `svg_prefixed`: Angular's `svg:` prefix named the namespace.
    fn tag(&self, name: &str, lowercase: &str, html: bool, svg_prefixed: bool) -> Tag {
        if self.rules.html {
            let table = tags::html(lowercase, self.rules.whatwg);
            if html {
                if self.rules.html_raw_text
                    && matches!(
                        lowercase,
                        "iframe" | "xmp" | "noembed" | "noframes" | "noscript" | "plaintext"
                    )
                {
                    return Tag { content: Content::Raw, ..table };
                }
                return table;
            }
            // `angular-html-parser` reads raw text by name in every namespace, and nothing else of the table.
            // SVG `<title>` is the exception it declares but its tokenizer misses, as browsers read it (DIVERGENCES.md#svg-title);
            // Angular's compiler applies it to `svg:title` only.
            let markup = !self.rules.angular || svg_prefixed;
            let content =
                if lowercase == "title" && markup { Content::Normal } else { table.content };
            return Tag { content, ..Tag::default() };
        }
        if self.rules.svelte {
            return tags::svelte(name);
        }
        // Vue and Astro: void tags and `pre` by exact name; no implicit closing.
        let exact = tags::html(name, false);
        let content = if self.rules.astro {
            // `script` and `style`, raw text in every namespace, as its compiler reads them; no escapable raw text
            if matches!(name, "script" | "style") { Content::Raw } else { Content::Normal }
        } else if html
            // Vue: raw text in HTML only, by a name its tokenizer matches: the first two letters lowercase, the rest in any case
            // (`<tiTLE>`; `<Title>` is a component).
            && name.as_bytes().get(..2).is_some_and(|start| start.iter().all(u8::is_ascii_lowercase))
        {
            tags::html(lowercase, false).content
        } else {
            Content::Normal
        };
        Tag {
            void: exact.void,
            content,
            ignores_first_lf: html && exact.ignores_first_lf,
            ..Tag::default()
        }
    }

    // --- Tree

    /// Appends a node as the last child of the current element.
    fn push(&mut self, kind: NodeKind<'a>, span: Span) -> NodeId {
        self.push_under(self.parent(), kind, span)
    }

    fn push_under(&mut self, parent: NodeId, kind: NodeKind<'a>, span: Span) -> NodeId {
        let id = NodeId::from_index(self.nodes.len());
        let prev = self.nodes[parent.index()].last_child;
        self.nodes.push(Node {
            kind,
            span,
            parent: Some(parent),
            next: None,
            first_child: None,
            last_child: None,
        });
        match prev {
            Some(prev) => self.nodes[prev.index()].next = Some(id),
            None => self.nodes[parent.index()].first_child = Some(id),
        }
        self.nodes[parent.index()].last_child = Some(id);
        id
    }

    fn element_mut(&mut self, id: NodeId) -> &mut Element<'a> {
        match &mut self.nodes[id.index()].kind {
            NodeKind::Element(el) => el,
            _ => unreachable!("`id` is an element's"),
        }
    }

    /// `at` is where the element's content ends when it has no end tag.
    fn close(&mut self, open: &Open<'a>, end_tag: Option<EndTag>, at: usize) {
        self.element_mut(open.id).end_tag = end_tag;
        let node = &mut self.nodes[open.id.index()];
        let end = end_tag.map_or(at, |tag| tag.span.end as usize);
        node.span = span(node.span.start as usize, end);
    }

    /// Closes the open elements above the first `len` at `at`, when each is omittable;
    /// `false`, closing none, when one is not.
    fn close_omitted_above(&mut self, len: usize, at: usize) -> bool {
        let omittable = self.stack[len..].iter().all(|open| open.omittable);
        if omittable {
            self.close_down_to(len, at);
        }
        omittable
    }

    /// Closes the open elements from `stack[len]` up at `at`, without end tags.
    fn close_down_to(&mut self, len: usize, at: usize) {
        while self.stack.len() > len {
            let open = self.stack.pop().expect("len < stack.len()");
            self.close(&open, None, at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[expect(clippy::literal_string_with_formatting_args, reason = "Svelte's `{:else}`")]
    fn errors() {
        use DiagnosticKind::*;
        for (source, dialect, kind, at) in [
            ("<!-- a", Dialect::Html, UnterminatedComment, 0),
            ("<!x", Dialect::Html, UnterminatedComment, 0),
            ("<![CDATA[ a", Dialect::Html, UnterminatedCdata, 0),
            ("<!doctype html", Dialect::Html, UnterminatedDocType, 0),
            ("<div", Dialect::Html, UnterminatedStartTag, 0),
            ("</div", Dialect::Html, UnterminatedEndTag, 0),
            // Angular reads the `{{` as text, then the `}` closes no block
            ("{{ '<b>' }}", Dialect::Angular, UnexpectedBlockClose, 9),
            // No `}` after an ICU's last case: an unclosed ICU
            ("{messages.length, plural, =0 {one}", Dialect::Angular, InvalidIcu, 0),
            ("a @letter", Dialect::Angular, IncompleteLet, 2),
            ("@let 1 = 2;", Dialect::Angular, IncompleteLet, 0),
            ("@let a-b = 1;", Dialect::Angular, IncompleteLet, 0),
            ("@let a = 1", Dialect::Angular, IncompleteLet, 0),
            ("@let a = ';'", Dialect::Angular, IncompleteLet, 0),
            ("<div a /* c", Dialect::Angular, UnterminatedStartTag, 0),
            // The comment runs past the `>`, to the end
            ("<div // c>x</div>", Dialect::Angular, UnterminatedStartTag, 0),
            ("<a b='c>", Dialect::Html, UnterminatedAttributeValue, 5),
            ("<a / b>", Dialect::Html, UnexpectedCharacterInTag, 3),
            ("<a \"b\">", Dialect::Html, UnexpectedCharacterInTag, 3),
            ("<a b\"c=1>", Dialect::Html, UnexpectedCharacterInTag, 4),
            ("<a b=\"c(\"d\")\">", Dialect::Html, UnexpectedCharacterInTag, 10),
            ("<template><a b\"c=1></a></template>", Dialect::Vue, UnexpectedCharacterInTag, 14),
            ("<template><a / b></a></template>", Dialect::Vue, UnexpectedCharacterInTag, 13),
            ("<script>a", Dialect::Html, UnterminatedRawText, 0),
            ("<script><!--<script></script>", Dialect::Html, UnterminatedRawText, 0),
            ("</div>", Dialect::Html, UnexpectedEndTag, 0),
            ("<div><span></div>", Dialect::Html, UnexpectedEndTag, 11),
            ("<br></br>", Dialect::Html, VoidEndTag, 4),
            ("<template>{{ a</template>", Dialect::Vue, UnterminatedInterpolation, 10),
            ("<template><p><div></p></template>", Dialect::Vue, UnexpectedEndTag, 18),
            ("<docs>a", Dialect::Vue, UnterminatedRawText, 0),
            ("a<//>", Dialect::Html, UnexpectedEndTag, 1),
            // An omitted element's end tag where WHATWG reads it with an error
            ("<div></body>", Dialect::Html, UnexpectedEndTag, 5),
            ("<p>x</p></head>", Dialect::Html, UnexpectedEndTag, 8),
            ("<body></body></body>", Dialect::Html, UnexpectedEndTag, 13),
            ("<html></html></body>", Dialect::Html, UnexpectedEndTag, 13),
            ("</html></body>", Dialect::Html, UnexpectedEndTag, 7),
            ("</head></head>", Dialect::Html, UnexpectedEndTag, 7),
            ("<template></body></template>", Dialect::Vue, UnexpectedEndTag, 10),
            // Astro: nothing closes an element but its end tag, which matches as written
            ("<p>a<p>b", Dialect::Astro, UnclosedElement, 4),
            ("<li>a<li>b</li>", Dialect::Astro, UnclosedElement, 0),
            ("<DIV></div>", Dialect::Astro, UnexpectedEndTag, 5),
            // What its compiler drops is no tree of ours
            ("<p>a</p></p><b>after</b>", Dialect::Astro, UnexpectedEndTag, 8),
            // Expressions
            ("<p>{a</p>", Dialect::Astro, UnterminatedExpression, 3),
            ("<p a=`b>", Dialect::Astro, UnterminatedExpression, 5),
            ("{a && <p>x}", Dialect::Astro, UnexpectedBrace, 10),
            ("{a && <p>x", Dialect::Astro, UnclosedElement, 6),
            ("<C<T>a", Dialect::Astro, UnterminatedStartTag, 0),
            ("<C<{a: '>'}", Dialect::Astro, UnterminatedStartTag, 0),
            // Svelte: every `<` is markup, every `{` a tag
            ("a < b", Dialect::Svelte, InvalidTagName, 2),
            ("<?xml?>", Dialect::Svelte, InvalidTagName, 0),
            ("<p>a", Dialect::Svelte, UnclosedElement, 0),
            ("<div></ div>", Dialect::Svelte, UnexpectedEndTag, 5),
            ("<div></div x>", Dialect::Svelte, UnexpectedEndTag, 5),
            ("<br></br>", Dialect::Svelte, VoidEndTag, 4),
            // A component closes by its end tag only; an element inside it by its ancestor's
            ("<div><C></div>", Dialect::Svelte, UnexpectedEndTag, 8),
            ("{#if a}<p>x{/if}", Dialect::Svelte, UnexpectedBlockClose, 11),
            ("<div>{#if a}</div>{/if}", Dialect::Svelte, UnexpectedEndTag, 12),
            ("{#if a}x", Dialect::Svelte, UnclosedBlock, 0),
            ("{#if a}{/each}", Dialect::Svelte, UnexpectedBlockClose, 7),
            ("{/}/.test(a)}", Dialect::Svelte, UnexpectedBlockClose, 0),
            ("{:else}", Dialect::Svelte, UnexpectedBlockClose, 0),
            ("{#if a}{:else}{:else}{/if}", Dialect::Svelte, InvalidTag, 14),
            ("{#if a}{:else}{:else if b}{/if}", Dialect::Svelte, InvalidTag, 14),
            ("{#if a}{:elseif b}{/if}", Dialect::Svelte, InvalidTag, 7),
            ("{#each a}{:else if b}{/each}", Dialect::Svelte, InvalidTag, 9),
            ("{#await a}{:then}{:then}{/await}", Dialect::Svelte, InvalidTag, 17),
            ("{#await a then}{:then}{/await}", Dialect::Svelte, InvalidTag, 15),
            ("{#await a}{:then }{/await}", Dialect::Svelte, InvalidTag, 10),
            ("{#await p then (v)}{/await}", Dialect::Svelte, InvalidTag, 0),
            ("{#iffy}", Dialect::Svelte, InvalidTag, 4),
            ("{#if(a)}{/if}", Dialect::Svelte, InvalidTag, 4),
            ("{#each}{/each}", Dialect::Svelte, InvalidTag, 6),
            ("{#each xs as}{/each}", Dialect::Svelte, InvalidTag, 12),
            ("{#each xs as x y}{/each}", Dialect::Svelte, InvalidTag, 0),
            ("{#snippet f}{/snippet}", Dialect::Svelte, InvalidTag, 0),
            ("{#snippet f(a}{/snippet}", Dialect::Svelte, InvalidTag, 0),
            ("{}", Dialect::Svelte, InvalidTag, 0),
            ("{ /* c */ }", Dialect::Svelte, InvalidTag, 0),
            ("{@htm a}", Dialect::Svelte, InvalidTag, 0),
            ("{@html(a)}", Dialect::Svelte, InvalidTag, 6),
            ("{@const a}", Dialect::Svelte, InvalidTag, 0),
            // Unbalanced template literals, deep: no recursion overflows
            (&format!("{{#snippet f<{}", "`${".repeat(100_000)), Dialect::Svelte, InvalidTag, 0),
            ("{var a = 1}", Dialect::Svelte, InvalidTag, 1),
            ("{type A = B}", Dialect::Svelte, InvalidTag, 1),
            ("{let a = 1; b}", Dialect::Svelte, InvalidTag, 0),
            ("{let a = 1 /* c */}", Dialect::Svelte, InvalidTag, 0),
            ("{a", Dialect::Svelte, UnterminatedExpression, 0),
            ("<p a={b>", Dialect::Svelte, UnterminatedExpression, 5),
            ("<p a=\"{#if b}\">", Dialect::Svelte, InvalidTag, 6),
            ("<textarea>{@html a}</textarea>", Dialect::Svelte, InvalidTag, 10),
            ("<p {}>", Dialect::Svelte, InvalidAttribute, 3),
            ("<p {a.b}>", Dialect::Svelte, InvalidAttribute, 3),
            ("<p on:click=\"f\">", Dialect::Svelte, InvalidAttribute, 12),
            ("<p on:click=\" {f}\">", Dialect::Svelte, InvalidAttribute, 12),
            ("<p on:={f}>", Dialect::Svelte, InvalidAttribute, 3),
            ("<p a=>", Dialect::Svelte, InvalidAttribute, 5),
            ("<p =a>", Dialect::Svelte, UnexpectedCharacterInTag, 3),
            ("<script>a", Dialect::Svelte, UnterminatedRawText, 0),
            ("<style>a {}</style x>", Dialect::Svelte, UnterminatedRawText, 0),
        ] {
            let allocator = Allocator::default();
            let diagnostic = Parser::new(&allocator, source, dialect).parse().unwrap_err();
            assert_eq!((diagnostic.kind, diagnostic.span.start), (kind, at), "{source:?}");
            assert!(diagnostic.span.end as usize <= source.len(), "{source:?}");
        }
    }

    /// Template placeholders (`PH0` as `${Tag}`): `/>` closes, and an end tag named by one closes the innermost one.
    #[test]
    fn template_placeholders() {
        fn tree(source: &str, root: &Root<'_>, id: NodeId) -> String {
            let children = root.children(id).map(|(child, node)| match &node.kind {
                NodeKind::Element(el) => {
                    format!("{}[{}]", el.name.slice(source), tree(source, root, child))
                }
                _ => node.span.slice(source).to_owned(),
            });
            children.collect::<Vec<_>>().join(" ")
        }
        let allocator = Allocator::default();
        let parse = |source| {
            Parser::new(&allocator, source, Dialect::Html)
                .with_options(ParserOptions {
                    template_placeholder: Some(|name| name.starts_with("PH")),
                })
                .parse()
        };
        for (source, expected) in [
            ("<PH0 a=PH1><PH2 /><p>a</PH3><PH4>b<//>", "PH0[PH2[] p[a]] PH4[b]"),
            ("<PH0><PH1>a</PH2></PH3>", "PH0[PH1[a]]"),
        ] {
            assert_eq!(
                tree(source, &parse(source).unwrap(), NodeId::DOCUMENT),
                expected,
                "{source:?}"
            );
        }
        for source in ["<div></PH0>", "<PH0></div>", "<PH0><span>a</PH1>"] {
            assert_eq!(
                parse(source).unwrap_err().kind,
                DiagnosticKind::UnexpectedEndTag,
                "{source:?}"
            );
        }
    }

    /// `{{ }}` in an Angular attribute value, read as in text; a bound name (`[a]`, `#a`) holds none.
    #[test]
    fn angular_attribute_interpolations() {
        let allocator = Allocator::default();
        for (source, expected) in [
            (r#"<p a="x {{ b }} {{ '}}' }}">"#, &[" b ", " '}}' "][..]),
            (r#"<p a='{{ b // "c }}'>"#, &[r#" b // "c "#]),
            (r#"<p a="{{ b">"#, &[]),
            (r#"<p a="{{ <b> }} {{ c }}">"#, &[" c "]),
            ("<p a={{b}}>", &["b"]),
            ("<p [a]=\"{{ b }}\">", &[]),
            ("<p #a=\"{{ b }}\">", &[]),
            ("<p [(a]=\"{{ b }}\">", &[" b "]),
        ] {
            let root = Parser::new(&allocator, source, Dialect::Angular).parse().unwrap();
            let (_, node) = root.children(NodeId::DOCUMENT).next().unwrap();
            let NodeKind::Element(el) = &node.kind else { panic!() };
            let found: Vec<_> = match &el.attributes[0].kind {
                AttributeKind::Angular(AngularAttribute::Interpolation(expressions)) => {
                    expressions.iter().map(|e| e.expression.slice(source)).collect()
                }
                _ => vec![],
            };
            assert_eq!(found, expected, "{source:?}");
        }
    }

    /// A conditional comment whose content does not parse keeps it unparsed instead of failing.
    #[test]
    fn unparsable_conditional_comment() {
        let allocator = Allocator::default();
        for source in ["<!--[if IE]></p><![endif]-->", "<!--[if IE]></body><![endif]-->"] {
            let root = Parser::new(&allocator, source, Dialect::Html).parse().unwrap();
            let (id, node) = root.children(NodeId::DOCUMENT).next().unwrap();
            let NodeKind::ConditionalComment(comment) = &node.kind else { panic!() };
            assert!(!comment.parsed, "{source:?}");
            assert!(root.children(id).next().is_none());
        }
    }
}
