#![expect(clippy::print_stdout)]
use oxc_htmlish_parser::{Allocator, Dialect, Parser};

fn main() {
    let path = std::env::args().nth(1).expect("usage: parse <file>");
    let source = std::fs::read_to_string(&path).expect("failed to read file");
    // `*.component.html` reads as Angular, as in oxc's formatter example.
    let dialect =
        if std::path::Path::new(&path).extension().is_some_and(|e| e.eq_ignore_ascii_case("vue")) {
            Dialect::Vue
        } else if std::path::Path::new(&path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("astro"))
        {
            Dialect::Astro
        } else if path.ends_with(".component.html") {
            Dialect::Angular
        } else if std::path::Path::new(&path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("xhtml") || e.eq_ignore_ascii_case("xht"))
        {
            Dialect::Xhtml
        } else {
            Dialect::Html
        };
    let allocator = Allocator::default();
    match Parser::new(&allocator, &source, dialect).parse() {
        Ok(root) => println!("{root:#?}"),
        Err(diagnostic) => println!("Error: {diagnostic}"),
    }
}
