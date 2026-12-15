//! The tag table: the only HTML tree-construction knowledge the parser has.
//!
//! Lookups take lowercase names; the parser's `Builder::tag` applies each dialect's case and namespace policy on top.
//! Implicit closing follows WHATWG's optional end tags in HTML, where browsers build the page from the source,
//! and Angular's compiler's table (`html_tags.ts`, as `angular-html-parser` forks it) in Angular; Vue closes nothing implicitly.

use crate::ast::{Content, Namespace};

/// The void elements' names: one pattern for [`html`]'s match and [`is_void`].
macro_rules! void_names {
    () => {
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    };
}

/// What the table says about one element.
#[derive(Clone, Copy, Default)]
pub struct Tag {
    pub void: bool,
    pub content: Content,
    /// HTML drops a line break right after the start tag.
    pub ignores_first_lf: bool,
    /// An ancestor's end tag may close it implicitly.
    pub closed_by_parent: bool,
    /// Start tags that close it when opened right inside it.
    pub closed_by: &'static [&'static str],
}

/// `whatwg`: WHATWG's optional end tags; otherwise `angular-html-parser`'s.
pub fn html(lowercase: &str, whatwg: bool) -> Tag {
    // WHATWG adds `details`, `dialog`, `figcaption`, `figure`, `menu` and `search`,
    // which would make a written `</p>` after them an error (`<p><figure></figure></p>`).
    const P_CLOSERS: &[&str] = &[
        "address",
        "article",
        "aside",
        "blockquote",
        "div",
        "dl",
        "fieldset",
        "footer",
        "form",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "header",
        "hgroup",
        "hr",
        "main",
        "nav",
        "ol",
        "p",
        "pre",
        "section",
        "table",
        "ul",
    ];
    const RUBY: &[&str] = &["rb", "rt", "rtc", "rp"];
    let closes =
        |closed_by_parent, closed_by| Tag { closed_by_parent, closed_by, ..Tag::default() };
    match lowercase {
        void_names!() => Tag { void: true, ..Tag::default() },
        "script" | "style" => Tag { content: Content::Raw, ..Tag::default() },
        "textarea" => Tag { content: Content::Escapable, ignores_first_lf: true, ..Tag::default() },
        "title" => Tag { content: Content::Escapable, ..Tag::default() },
        "pre" | "listing" => Tag { ignores_first_lf: true, ..Tag::default() },
        "p" => closes(true, P_CLOSERS),
        "thead" => closes(false, &["tbody", "tfoot"]),
        "tbody" => closes(true, &["tbody", "tfoot"]),
        "tfoot" => closes(true, &["tbody"]),
        // Without the `tbody` WHATWG would insert, a row's group ends with it
        "tr" if whatwg => closes(true, &["tr", "tbody", "tfoot"]),
        "tr" => closes(true, &["tr"]),
        "td" | "th" => closes(true, &["td", "th"]),
        "li" => closes(true, &["li"]),
        "dt" => closes(false, &["dt", "dd"]),
        "dd" => closes(true, &["dt", "dd"]),
        "rb" | "rt" | "rp" => closes(true, RUBY),
        "rtc" => closes(true, &["rb", "rtc", "rp"]),
        "optgroup" if whatwg => closes(true, &["optgroup", "hr"]),
        "optgroup" => closes(true, &["optgroup"]),
        "option" if whatwg => closes(true, &["option", "optgroup", "hr"]),
        "option" => closes(true, &["option", "optgroup"]),
        // Not at what it cannot hold: pages put elements there before an explicit `</head>`
        "head" if whatwg => closes(true, &["body"]),
        // Closed by what may follow them in a table
        "caption" | "colgroup" if whatwg => {
            closes(true, &["colgroup", "thead", "tbody", "tfoot", "tr"])
        }
        "body" if whatwg => closes(true, &[]),
        _ => Tag::default(),
    }
}

/// Svelte's table, by the name as written (`html-tree-validation.js`'s `autoclosing_children` and `is_void`):
/// a start tag closes its direct parent only, and an ancestor's end tag closes an element that is no component,
/// `svelte:` element or `slot` (its `RegularElement`).
pub fn svelte(name: &str) -> Tag {
    const P_CLOSERS: &[&str] = &[
        "address",
        "article",
        "aside",
        "blockquote",
        "div",
        "dl",
        "fieldset",
        "footer",
        "form",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "header",
        "hgroup",
        "hr",
        "main",
        "menu",
        "nav",
        "ol",
        "p",
        "pre",
        "section",
        "table",
        "ul",
    ];
    let closes = |closed_by| Tag { closed_by_parent: true, closed_by, ..Tag::default() };
    match name {
        _ if is_void(name) || matches!(name, "command" | "keygen") => {
            Tag { void: true, ..Tag::default() }
        }
        "script" | "style" => {
            Tag { content: Content::Raw, closed_by_parent: true, ..Tag::default() }
        }
        "textarea" => Tag {
            content: Content::Escapable,
            ignores_first_lf: true,
            closed_by_parent: true,
            ..Tag::default()
        },
        "pre" | "listing" => {
            Tag { ignores_first_lf: true, closed_by_parent: true, ..Tag::default() }
        }
        "li" => closes(&["li"]),
        "dt" | "dd" => closes(&["dt", "dd"]),
        "rt" | "rp" => closes(&["rt", "rp"]),
        "p" => closes(P_CLOSERS),
        "optgroup" => closes(&["optgroup"]),
        "option" => closes(&["option", "optgroup"]),
        "thead" | "tbody" => closes(&["tbody", "tfoot"]),
        "tfoot" => closes(&["tbody"]),
        "tr" => closes(&["tr", "tbody"]),
        "td" | "th" => closes(&["td", "th", "tr"]),
        // A component's, a `svelte:` element's and a `slot`'s is no `RegularElement`
        _ => Tag {
            closed_by_parent: !(super::svelte::is_component_name(name)
                || name.starts_with("svelte:")
                || name == "slot"),
            ..Tag::default()
        },
    }
}

/// A void element, by its lowercase name.
pub fn is_void(lowercase: &str) -> bool {
    matches!(lowercase, void_names!())
}

/// What `head` holds before the body starts, by the lowercase name.
pub fn is_head_content(lowercase: &str) -> bool {
    matches!(
        lowercase,
        "base"
            | "basefont"
            | "bgsound"
            | "link"
            | "meta"
            | "noframes"
            | "noscript"
            | "script"
            | "style"
            | "template"
            | "title"
    )
}

/// The namespace an element named `key` opens in, given the one its parent's children inherit.
pub fn namespace(key: &str, inherited: Namespace) -> Namespace {
    match key {
        "svg" => Namespace::Svg,
        "math" => Namespace::MathMl,
        _ => inherited,
    }
}

/// The namespace an element's children inherit: `foreignObject` holds HTML again.
pub fn children_namespace(name: &str, namespace: Namespace) -> Namespace {
    if namespace == Namespace::Svg && name.eq_ignore_ascii_case("foreignObject") {
        Namespace::Html
    } else {
        namespace
    }
}

/// Lowercases `name` into `buf`.
/// Names longer than every table entry come back as `""`, which matches nothing.
pub fn lowercase<'b>(name: &str, buf: &'b mut [u8; 16]) -> &'b str {
    let Some(buf) = buf.get_mut(..name.len()) else { return "" };
    buf.copy_from_slice(name.as_bytes());
    buf.make_ascii_lowercase();
    // ASCII lowercasing keeps the bytes valid UTF-8
    std::str::from_utf8(buf).unwrap_or("")
}
