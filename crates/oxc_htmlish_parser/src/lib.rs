//! oxc-htmlish-parser parses HTML and HTML-based template languages
//! into a span-faithful typed AST, designed for building formatters.
//!
//! It is not a spec-compliant HTML parser: there is no WHATWG tree construction,
//! only a tag table (void elements, raw text, implicit closing).
//! Dialects are a [`Dialect`] switch over one parser and one AST.
//!
//! ## Basic Usage
//!
//! ```rust
//! use oxc_htmlish_parser::{Allocator, Dialect, Parser, ast::NodeId};
//!
//! let allocator = Allocator::default();
//! let root = Parser::new(&allocator, "<p>Hello</p>\n", Dialect::Html).parse().unwrap();
//! // `<p>` and the trailing line break, under the document node.
//! assert_eq!(root.children(NodeId::DOCUMENT).count(), 2);
//! ```

pub mod ast;
mod diagnostic;
pub mod js;
mod parser;
mod span;

pub use diagnostic::{Diagnostic, DiagnosticKind};
pub use oxc_allocator::Allocator;
pub use parser::{Dialect, Parser, ParserOptions};
pub use span::Span;
