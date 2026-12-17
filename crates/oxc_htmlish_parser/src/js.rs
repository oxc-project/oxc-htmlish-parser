//! What a host's syntax reads of JS's tokens.
//!
//! For a consumer that would otherwise read them from the source:
//! the names a JS identifier can be, an Astro name written as JSX, a string's value, a lone comment's text.
//!
//! Pure functions over text, as the AST holds the code as spans; the lexer that ends an expression is the parser's own.

use cow_utils::CowUtils;

use crate::parser::js::{comment_end, skip_ws};

/// `name` is an ASCII JS identifier (`a`, `_a`, `$a1`), as an attribute's name can be one.
pub fn is_ascii_identifier(name: &str) -> bool {
    is_ascii_name(name, false)
}

/// `name` is one of JS's reserved words, those it disallows as an identifier where it may (`let`, `static`, `await`, …) included:
/// no variable is named so.
pub fn is_reserved_word(name: &str) -> bool {
    matches!(
        name,
        "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "import"
            | "in"
            | "instanceof"
            | "new"
            | "null"
            | "return"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
            | "let"
            | "static"
            | "implements"
            | "interface"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "await"
    )
}

/// An Astro element's name that reads as the same name written as JSX (in Astro's `jsx`, its markup is JS's).
///
/// `a`, `a-b`, `a:b`, `a.b.c` (of identifiers), a fragment's (empty).
/// Astro's choice, as its compiler reads names otherwise than JSX does:
/// a subset of JSX's names, ASCII only and a member expression's parts without `-` (JSX reads `<a-b.c>` and `<é>` too).
pub fn is_astro_jsx_element_name(name: &str) -> bool {
    if name.contains('.') {
        name.split('.').all(|part| is_ascii_name(part, false))
    } else {
        name.is_empty() || is_astro_jsx_attribute_name(name)
    }
}

/// An Astro attribute's name that reads as the same name written as JSX: `a`, `a-b`, `a:b`;
/// as [`is_astro_jsx_element_name`], a subset of JSX's, ASCII only.
pub fn is_astro_jsx_attribute_name(name: &str) -> bool {
    let ok = |part: &str| is_ascii_name(part, true);
    match name.split_once(':') {
        Some((namespace, name)) => ok(namespace) && ok(name),
        None => ok(name),
    }
}

/// `code` is a string whose value is one space, with no comment (`" "`, `' '`, `"\x20"`, `"\u{20}"`):
/// what JSX reads, and JS prints, as whitespace (`{" "}`).
pub fn is_space_string(code: &str) -> bool {
    let code = code.trim_ascii();
    let Some(body) = code
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .or_else(|| code.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\'')))
    else {
        return false;
    };
    // A line continuation is no character
    let body = body.cow_replace("\\\r\n", "");
    let body = body.cow_replace("\\\n", "");
    let body = body.cow_replace("\\\r", "");
    matches!(body.as_ref(), " " | "\\ " | "\\x20" | "\\u0020" | "\\40" | "\\040")
        || body.strip_prefix("\\u{").and_then(|hex| hex.strip_suffix('}')).is_some_and(|hex| {
            !hex.is_empty()
                && hex.bytes().all(|b| b.is_ascii_hexdigit())
                && u32::from_str_radix(hex, 16) == Ok(0x20)
        })
}

/// The text of `code`'s only comment, where `code` is that comment and JS whitespace (`/* c */`, `// c`):
/// what an expression of no code says (`{/* prettier-ignore */}`), read as the parser reads comments.
pub fn lone_comment(code: &str) -> Option<&str> {
    let bytes = code.as_bytes();
    let start = skip_ws(bytes, 0);
    let end = comment_end(bytes, start)?;
    let text = if bytes[start + 1] == b'*' {
        // Closed: an unclosed one runs to the end
        (end >= start + 4 && code[..end].ends_with("*/")).then(|| &code[start + 2..end - 2])?
    } else {
        &code[start + 2..end]
    };
    (skip_ws(bytes, end) == bytes.len()).then_some(text)
}

/// An ASCII JS identifier, or a JSX name's part where `dash` (`a-b`).
fn is_ascii_name(name: &str, dash: bool) -> bool {
    name.bytes().next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_' || b == b'$')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || (dash && b == b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(
            is_ascii_identifier("$a1") && !is_ascii_identifier("a-b") && !is_ascii_identifier("1a")
        );
        assert!(is_reserved_word("await") && !is_reserved_word("of"));
        assert!(
            is_astro_jsx_element_name("a.b.c")
                && is_astro_jsx_element_name("a:b")
                && is_astro_jsx_element_name("")
        );
        assert!(!is_astro_jsx_element_name("a.b-c") && !is_astro_jsx_attribute_name("a:b:c"));
    }

    #[test]
    fn space_string() {
        for code in [r#"" ""#, "' '", r#""\x20""#, r#""\u{0020}""#, "\" \\\n\"", r#""\40""#] {
            assert!(is_space_string(code), "{code}");
        }
        for code in [r#""  ""#, r#""a""#, "` `", r#"" " /* c */"#, r#""\u{}""#] {
            assert!(!is_space_string(code), "{code}");
        }
    }

    #[test]
    fn comment() {
        assert_eq!(lone_comment(" /* prettier-ignore */ "), Some(" prettier-ignore "));
        assert_eq!(lone_comment("// c"), Some(" c"));
        assert_eq!(lone_comment("/* a */ /* b */"), None);
        assert_eq!(lone_comment("// a\n// b"), None);
        assert_eq!(lone_comment("// a\u{2028}// b"), None);
        assert_eq!(lone_comment("\u{a0}/* c */"), Some(" c "));
        assert_eq!(lone_comment("/*/"), None);
        assert_eq!(lone_comment("a"), None);
    }
}
