//! Parse errors.
//!
//! Only truly broken structure is an error (as in Prettier); the parse stops at the first one.
//! What a dialect's own compiler accepts is never an error here (unknown entities, `<DIV></div>`, `{{ a<b }}` in Vue),
//! but for what is not parsed yet (AGENTS.md).

use std::fmt::Display;

use crate::span::Span;

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub span: Span,
}

impl Diagnostic {
    pub(crate) fn new(kind: DiagnosticKind, span: Span) -> Self {
        Self { kind, span }
    }

    /// Its span inside `source` on characters' boundaries, which [`Span::slice`] takes:
    /// a span the parser points one byte past the end or into a character with (at the end, `é`) covers what is there.
    pub(crate) fn within(mut self, source: &str) -> Self {
        let end = source.ceil_char_boundary((self.span.end as usize).min(source.len()));
        let start = source.floor_char_boundary((self.span.start as usize).min(end));
        self.span = crate::span::span(start, end);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiagnosticKind {
    /// The source exceeds the maximum supported size (4 GiB).
    SourceTooLong,
    UnterminatedComment,
    UnterminatedCdata,
    UnterminatedDocType,
    UnterminatedStartTag,
    UnterminatedEndTag,
    UnterminatedAttributeValue,
    UnterminatedInterpolation,
    /// A raw text element (`<script>`, `<style>`, a Vue SFC block, …) without its end tag.
    UnterminatedRawText,
    /// A `/` that no `>` follows in a start tag, or a quote in an attribute name.
    UnexpectedCharacterInTag,
    /// An end tag with no open element to close,
    /// or one that would close an element whose end tag cannot be omitted.
    UnexpectedEndTag,
    /// `</br>`, outside a Vue SFC (where it is text).
    VoidEndTag,
    /// Angular: `@if (a)` without `{`, or parameters without `)`.
    IncompleteBlock,
    /// Angular: a `}` with no open block to close,
    /// or one that would close an element whose end tag cannot be omitted.
    /// Svelte: a `{/…}` or `{:…}` the innermost open block does not take (an element is open, another block's).
    UnexpectedBlockClose,
    /// Angular: a block without its `}`; Svelte: a block without its `{/…}`.
    UnclosedBlock,
    /// Angular: `@let` not followed by whitespace, a name, `=`, and a value up to `;`.
    IncompleteLet,
    /// Angular: an ICU expression without its `,`s, a case without its `{`, or either without its `}`.
    InvalidIcu,
    /// Astro and Svelte: an element without its end tag (`<p>a`), which their compilers report.
    UnclosedElement,
    /// Astro and Svelte: an expression's `{` without its `}`, or an Astro template literal value's backtick without its own.
    UnterminatedExpression,
    /// Astro: a `}` in an expression's markup that closes no expression (`{a && <p>x}`).
    UnexpectedBrace,
    /// Svelte: a `<` no name its compiler reads follows (`a < b`, `<1>`, `<?xml?>`).
    InvalidTagName,
    /// Svelte: a tag (`{…}`) its compiler reports: an unknown `{@…}` or `{#…}`, one without its whitespace or parts,
    /// an empty expression, a declaration it does not read (`{var a}`, two statements), a branch where none goes.
    InvalidTag,
    /// Svelte: an attribute its compiler reports: an empty shorthand or unquoted value, a directive without a name,
    /// or with text in its value (`on:click="f"`).
    InvalidAttribute,
}

impl Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self.kind {
            DiagnosticKind::SourceTooLong => "source exceeds the maximum supported size (4 GiB)",
            DiagnosticKind::UnterminatedComment => "unterminated comment",
            DiagnosticKind::UnterminatedCdata => "unterminated CDATA section",
            DiagnosticKind::UnterminatedDocType => "unterminated doctype",
            DiagnosticKind::UnterminatedStartTag => "unterminated start tag",
            DiagnosticKind::UnterminatedEndTag => "unterminated end tag",
            DiagnosticKind::UnterminatedAttributeValue => "unterminated attribute value",
            DiagnosticKind::UnterminatedInterpolation => "unterminated interpolation",
            DiagnosticKind::UnterminatedRawText => "missing end tag of raw text element",
            DiagnosticKind::UnexpectedCharacterInTag => "unexpected character in tag",
            DiagnosticKind::UnexpectedEndTag => "unexpected end tag",
            DiagnosticKind::VoidEndTag => "void elements do not have end tags",
            DiagnosticKind::IncompleteBlock => "incomplete block",
            DiagnosticKind::UnexpectedBlockClose => "unexpected block close",
            DiagnosticKind::UnclosedBlock => "unclosed block",
            DiagnosticKind::IncompleteLet => "incomplete @let declaration",
            DiagnosticKind::InvalidIcu => "invalid ICU message",
            DiagnosticKind::UnclosedElement => "element without its end tag",
            DiagnosticKind::UnterminatedExpression => "unterminated expression",
            DiagnosticKind::UnexpectedBrace => "unexpected `}`",
            DiagnosticKind::InvalidTagName => "invalid tag name",
            DiagnosticKind::InvalidTag => "invalid tag",
            DiagnosticKind::InvalidAttribute => "invalid attribute",
        };
        write!(f, "{message} at {}..{}", self.span.start, self.span.end)
    }
}
