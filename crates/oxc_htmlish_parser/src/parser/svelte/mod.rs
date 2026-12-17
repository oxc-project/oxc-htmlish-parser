//! Svelte: tags (`{a}`, `{@html a}`, `{let a = 1}`), blocks (`{#if a}` … `{/if}`), the `{}` in attributes,
//! and the raw text of `script`, `style` and `textarea`, as its compiler reads them (`phases/1-parse/state/tag.js`, `element.js`).
//!
//! Svelte reads each piece of JS with acorn from where it starts, and takes the `}` (or the word) where acorn stops;
//! here the JS lexer (`js.rs`) finds that `}`, and a tag's parts split at what it saw in no bracket ([`Lexed`]):
//! `{#each}`'s last `as`, `{#await}`'s first `then` or `catch`.
//! A reading the lexer gets wrong ends in code JS rejects, which the caller's parse reports (AGENTS.md#scope).

use memchr::{memchr, memchr2, memmem};

use oxc_allocator::ArenaBox;

use super::*;

mod attribute;
mod block;

impl Builder<'_> {
    /// Text from `pos` up to the next `<`, split at tags; `}` is text.
    /// Every `<` is markup, which reports a name Svelte reads none of (`a < b`): `at_markup` need not tell.
    pub(super) fn svelte_text(&mut self) -> PResult<()> {
        let mut start = self.pos;
        while let Some(i) = memchr2(b'<', b'{', &self.bytes[self.pos..]) {
            self.pos += i;
            self.push_text(start, self.pos);
            if self.bytes[self.pos] == b'<' {
                return Ok(());
            }
            self.svelte_tag()?;
            start = self.pos;
        }
        self.pos = self.bytes.len();
        self.push_text(start, self.pos);
        Ok(())
    }

    /// The tag at `pos` (`{`), a block's included; whitespace may follow the `{` (`{ #if a}`).
    fn svelte_tag(&mut self) -> PResult<()> {
        let start = self.pos;
        let at = self.skip_js_ws(start + 1);
        match self.byte(at) {
            Some(b'#') => self.svelte_block_open(start, at + 1),
            Some(b':') => self.svelte_block_branch(start, at + 1),
            Some(b'@') => self.svelte_special_tag(start, at + 1),
            // `{/* c */ a}` and `{// c⏎a}` are expressions
            Some(b'/') if !matches!(self.byte(at + 1), Some(b'/' | b'*')) => {
                self.svelte_block_close(start, at + 1)
            }
            _ => {
                let declaration = self.svelte_declaration(at)?;
                let (code, lexed) = self.svelte_code(start, at)?;
                if declaration {
                    // One statement, which a comment does not follow: Svelte reads a `}` right after it
                    let after_semicolon =
                        lexed.semicolon.is_some_and(|at| self.skip_js_ws(at + 1) != lexed.end);
                    if after_semicolon || lexed.code_end != code.end as usize {
                        return invalid(start);
                    }
                }
                let kind = if declaration {
                    SvelteTagKind::Declaration
                } else {
                    SvelteTagKind::Expression
                };
                self.push_svelte_tag(start, lexed.end, SvelteTag { kind, code });
                Ok(())
            }
        }
    }

    /// Whether the code at `at` is a declaration (`let a = 1`), as Svelte tells one (`read_declaration`):
    /// `let` or `const` starting a statement acorn reads as one; `var`, `interface`, `enum` and a type alias are errors.
    fn svelte_declaration(&self, at: usize) -> PResult<bool> {
        let word_end = self.skip_js_word(at);
        // Its `/(?:var|interface|enum)\b/y`, `\b` past an ASCII word's character
        let unsupported = ["var", "interface", "enum"].iter().any(|word| {
            self.bytes[at..].starts_with(word.as_bytes())
                && !self
                    .byte(at + word.len())
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
        });
        if unsupported {
            return invalid(at);
        }
        let word = &self.bytes[at..word_end];
        if !matches!(word, b"let" | b"type") {
            return Ok(word == b"const");
        }
        let next = self.skip_js_trivia(word_end);
        let next_word = &self.bytes[next..self.skip_js_word(next)];
        let starts_identifier = self.byte(next).is_some_and(is_js_identifier_start);
        Ok(match word {
            // acorn's `isLet`
            b"let" => {
                matches!(self.byte(next), Some(b'[' | b'{' | b'\\'))
                    || (starts_identifier && !matches!(next_word, b"in" | b"instanceof"))
            }
            // A type alias (`type A = B`), which Svelte reports
            b"type"
                if starts_identifier
                    && !matches!(next_word, b"in" | b"instanceof" | b"as" | b"satisfies") =>
            {
                return invalid(at);
            }
            _ => false,
        })
    }

    /// `{@html a}`, `{@render a()}`, `{@debug a}`, `{@const a = b}`; `at` past the `@`.
    fn svelte_special_tag(&mut self, start: usize, at: usize) -> PResult<()> {
        let rest = &self.bytes[at..];
        // In Svelte's order, each by prefix: `{@debugx}` is `{@debug x}`
        let (kind, code, end) = if rest.starts_with(b"html") {
            let (code, lexed) = self.svelte_code(start, self.svelte_require_ws(at + 4)?)?;
            (SvelteTagKind::Html, code, lexed.end)
        } else if rest.starts_with(b"debug") {
            // `{@debug}`, `{@debug a, b}`
            let empty = self.skip_js_ws(at + 5);
            if self.byte(empty) == Some(b'}') {
                (SvelteTagKind::Debug, span(empty, empty), empty)
            } else {
                let (code, lexed) = self.svelte_code(start, at + 5)?;
                (SvelteTagKind::Debug, code, lexed.end)
            }
        } else if rest.starts_with(b"const") {
            let from = self.svelte_require_ws(at + 5)?;
            let (code, lexed) = self.svelte_code(start, from)?;
            // `pattern = value`, the pattern as its `read_pattern` reads one;
            // the value is in no sequence but in parentheses (`a = (b, c)`), which the caller's parse tells
            // (a comma in type arguments is no sequence's: `x as Record<K, V>`)
            let pattern_end = self.svelte_pattern_end(start, from, lexed.end)?;
            let assign = self.skip_js_ws(self.svelte_type_annotation_end(pattern_end, lexed.end));
            if self.byte(assign) != Some(b'=') {
                return invalid(start);
            }
            let (pattern, value) =
                (self.trimmed_js(from, assign), self.trimmed_js(assign + 1, lexed.end));
            if value.is_empty() {
                return invalid(start);
            }
            // The declaration Svelte reads, from its `const`
            (SvelteTagKind::Const { pattern, value }, span(at, code.end as usize), lexed.end)
        } else if rest.starts_with(b"render") {
            let (code, lexed) = self.svelte_code(start, self.svelte_require_ws(at + 6)?)?;
            (SvelteTagKind::Render, code, lexed.end)
        } else {
            return invalid(start);
        };
        self.push_svelte_tag(start, end, SvelteTag { kind, code });
        Ok(())
    }

    /// The content of the raw text element just opened (`start_tag`, its `name`), up to its end tag, as Svelte closes it:
    /// a root `script` at `</script` and whitespace before a `>`, a root `style` at its first `</style`, whitespace and `>` after it
    /// (DIVERGENCES.md#how-a-root-style-closes), and a `script` or `style` elsewhere at `</name>` exactly.
    pub(super) fn svelte_raw_text(
        &mut self,
        start_tag: Span,
        name: &str,
        root: bool,
    ) -> PResult<()> {
        let content_start = self.pos;
        let len = self.bytes.len();
        let unterminated = || error(DiagnosticKind::UnterminatedRawText, start_tag);
        let (close_start, gt) = if !root {
            let end_tag = if name == "script" { "</script>" } else { "</style>" };
            let Some(at) = self.find(content_start, len, end_tag.as_bytes()) else {
                return unterminated();
            };
            (at, at + end_tag.len() - 1)
        } else if name == "script" {
            let mut from = content_start;
            loop {
                let Some(at) = self.find(from, len, b"</script") else { return unterminated() };
                let gt = self.skip_js_ws(at + 8);
                if self.byte(gt) == Some(b'>') {
                    break (at, gt);
                }
                from = at + 1;
            }
        } else {
            let Some(at) = self.find(content_start, len, b"</style") else { return unterminated() };
            let gt = self.skip_js_ws(at + 7);
            if self.byte(gt) != Some(b'>') {
                return unterminated();
            }
            (at, gt)
        };
        self.close_raw_text(content_start, close_start, name.len(), gt);
        Ok(())
    }

    /// A `textarea`'s content up to its end tag (`</textarea`, case-insensitive, then whitespace or `>`), its `{}` expressions
    /// (`{#` and `{@` errors), read as Svelte's `read_sequence` reads them: the end tag's search skips them.
    pub(super) fn svelte_textarea(&mut self, start_tag: Span) -> PResult<()> {
        let mut start = self.pos;
        let (close_start, gt) = loop {
            let Some(i) = memchr2(b'<', b'{', &self.bytes[self.pos..]) else {
                return error(DiagnosticKind::UnterminatedRawText, start_tag);
            };
            self.pos += i;
            let at = self.pos;
            if self.bytes[at] == b'{' {
                self.push_text(start, at);
                let expression = self.svelte_value_expression(at)?;
                let tag = SvelteTag { kind: SvelteTagKind::Expression, code: expression.code };
                self.push_svelte_tag(at, expression.span.end as usize - 1, tag);
                start = self.pos;
                continue;
            }
            let name_end = at + 10;
            if self.starts_with_ci(at, "</textarea")
                && (self.byte(name_end) == Some(b'>') || self.js_ws_len(name_end) > 0)
                && let Some(gt) = memchr(b'>', &self.bytes[name_end..])
            {
                break (at, name_end + gt);
            }
            self.pos += 1;
        };
        self.close_raw_text(start, close_start, "textarea".len(), gt);
        Ok(())
    }

    // --- Helpers

    /// The code from `from` up to the `}` closing the `{` at `open`, trimmed, and what the lexer saw;
    /// code of no token (comments only too) is an error, as acorn reads none.
    fn svelte_code(&mut self, open: usize, from: usize) -> PResult<(Span, Lexed)> {
        let lexed = self.js(from, open, None)?;
        let code = self.trimmed_js(from, lexed.end);
        if lexed.code_end <= from {
            return invalid(open);
        }
        Ok((code, lexed))
    }

    fn trimmed_js(&self, from: usize, to: usize) -> Span {
        let (start, end) = trim_js(self.source, (from, to));
        span(start, end)
    }

    /// Past the whitespace at `at`, which must be some (its `require_whitespace`).
    fn svelte_require_ws(&self, at: usize) -> PResult<usize> {
        if self.js_ws_len(at) == 0 {
            return invalid(at);
        }
        Ok(self.skip_js_ws(at))
    }

    /// Past the JS identifier at `at`; `at` for none.
    fn svelte_identifier_end(&self, at: usize) -> usize {
        if self.byte(at).is_some_and(is_js_identifier_start) { self.skip_js_word(at) } else { at }
    }

    /// The tag from `start` through the `}` at `close`.
    fn push_svelte_tag(&mut self, start: usize, close: usize, tag: SvelteTag) {
        let tag = ArenaBox::new_in(tag, &self.allocator);
        self.push(NodeKind::SvelteTag(tag), span(start, close + 1));
        self.pos = close + 1;
    }

    /// Opens Svelte block or branch `id` on the stack.
    fn open_svelte(&mut self, id: NodeId, braced: Braced) {
        self.stack.push(Open {
            id,
            name: "",
            braced,
            tag: Tag::default(),
            omittable: false,
            look: Some(self.stack.len()),
            context: self.context(),
        });
    }

    /// Closes the block or branch at the top of the stack, its node ending at `end`.
    fn close_svelte(&mut self, end: usize) {
        let open = self.stack.pop().expect("a block or branch is open");
        let node = &mut self.nodes[open.id.index()];
        node.span = span(node.span.start as usize, end);
    }
}

fn invalid<T>(at: usize) -> PResult<T> {
    error(DiagnosticKind::InvalidTag, span(at, at + 1))
}

/// What Svelte's compiler reads of the component apart from its fragment (its AST's `Root`):
/// its language, its `module` script, its `options.preserveWhitespace`.
pub(super) fn read_root(root: &Root<'_>, source: &str) -> SvelteRoot {
    let (mut module_script, mut preserve_whitespace) = (None, false);
    for (id, node) in root.children(NodeId::DOCUMENT) {
        let NodeKind::Element(el) = &node.kind else { continue };
        let attribute = |name: &str| el.attributes.iter().find(|a| a.name.slice(source) == name);
        match el.key {
            // `module`, or `context="module"`, any other value of which it reports (`read/script.js`)
            "script" if el.kind == ElementKind::RootBlock && module_script.is_none() => {
                if attribute("module").is_some()
                    || attribute("context")
                        .and_then(|a| a.value)
                        .is_some_and(|value| value.span.slice(source) == "module")
                {
                    module_script = Some(id);
                }
            }
            "svelte:options" => {
                preserve_whitespace =
                    attribute("preserveWhitespace").is_some_and(|a| is_true(a, source));
            }
            _ => {}
        }
    }
    SvelteRoot { typescript: typescript(source.as_bytes()), module_script, preserve_whitespace }
}

/// A boolean option `true`: no value, or a value of one `{}` of the literal only (`get_boolean_value`), which reports any other.
fn is_true(attribute: &Attribute<'_>, source: &str) -> bool {
    let Some(value) = attribute.value else { return true };
    let AttributeKind::Svelte(svelte) = &attribute.kind else { return false };
    let [expression] = &svelte.expressions[..] else { return false };
    (value.quote == Quote::Brace || expression.span == value.span)
        && expression.code.slice(source) == "true"
}

/// Svelte's root-only meta tags (`root_only_meta_tags`): [`ElementKind::SvelteRootMeta`].
pub(super) fn is_root_meta(name: &str) -> bool {
    matches!(
        name,
        "svelte:head" | "svelte:options" | "svelte:window" | "svelte:document" | "svelte:body"
    )
}

/// Svelte's `regex_lang_attribute`, which makes the component TypeScript:
/// the first `<script` outside `<!-- -->` with whitespace after it and a `lang=` before its `>` (an attribute's name ending in `lang` too),
/// or after whole attributes whose quoted values may hold a `>` (`generics="T extends A<B>" lang="ts"`), valued `ts` (quoted or not).
fn typescript(bytes: &[u8]) -> bool {
    let find = |at: usize, what: &[u8]| memmem::find(&bytes[at..], what).map(|i| at + i);
    let mut at = 0;
    // The next script and comment, each found again only once passed
    let (mut script, mut comment) = (find(0, b"<script"), find(0, b"<!--"));
    loop {
        if script.is_some_and(|s| s < at) {
            script = find(at, b"<script");
        }
        if comment.is_some_and(|c| c < at) {
            comment = find(at, b"<!--");
        }
        match (script, comment) {
            (Some(script), Some(comment)) if comment < script => {
                let Some(end) = find(comment + 4, b"-->") else { return false };
                at = end + 3;
            }
            (Some(script), _) => {
                let ws = js::ws_len(bytes, script + 7);
                let gt = memchr(b'>', &bytes[script..]).map_or(bytes.len(), |i| script + i);
                let tag = &bytes[script + 7..gt];
                // Its `[^>]*` backtracks from the last `lang=` to the first whose value it reads
                let value = (gt < bytes.len() && ws > 0)
                    .then(|| {
                        memmem::rfind_iter(tag, b"lang=")
                            .find_map(|lang| lang_value(&tag[lang + 5..]))
                    })
                    .flatten()
                    .or_else(|| {
                        (ws > 0).then(|| lang_after_attributes(bytes, script + 7 + ws)).flatten()
                    });
                if let Some(value) = value {
                    return value == b"ts";
                }
                at = script + 7;
            }
            _ => return false,
        }
    }
}

/// Its other alternative, `(?:[^=>'"/]+=(?:"[^"]*"|'[^']*'|[^>\s]+)\s+)*lang=`, from `at`:
/// the value of the last `lang=` after whole attributes, each followed by whitespace, a `>` after it.
fn lang_after_attributes(bytes: &[u8], mut at: usize) -> Option<&[u8]> {
    let mut found = None;
    loop {
        if bytes[at..].starts_with(b"lang=")
            && let Some(value) = lang_value(&bytes[at + 5..])
            && memchr(b'>', &bytes[at + 5..]).is_some()
        {
            found = Some(value);
        }
        let name = bytes[at..].iter().position(|b| matches!(b, b'=' | b'>' | b'\'' | b'"' | b'/'));
        let Some(name) = name.filter(|&name| name > 0 && bytes[at + name] == b'=') else {
            return found;
        };
        at += name + 1;
        let len = if let Some(&q @ (b'"' | b'\'')) = bytes.get(at) {
            memchr(q, &bytes[at + 1..]).map(|close| close + 2)
        } else {
            let len = bytes[at..].iter().position(|b| *b == b'>' || b.is_ascii_whitespace());
            Some(len.unwrap_or(bytes.len() - at)).filter(|&len| len > 0)
        };
        let Some(len) = len else { return found };
        at += len;
        if js::ws_len(bytes, at) == 0 {
            return found;
        }
        at = js::skip_ws(bytes, at);
    }
}

/// The value after a `lang=` its `(["'])?([^"' >]+)\1` reads.
fn lang_value(value: &[u8]) -> Option<&[u8]> {
    let (quote, value) = match value.first() {
        Some(q @ (b'"' | b'\'')) => (Some(*q), &value[1..]),
        _ => (None, value),
    };
    let len =
        value.iter().position(|b| matches!(b, b'"' | b'\'' | b' ' | b'>')).unwrap_or(value.len());
    (len > 0 && quote.is_none_or(|q| value.get(len) == Some(&q))).then_some(&value[..len])
}

/// Svelte's compiler reads an element of this name as a component (`regex_valid_component_name`), leniently:
/// a name starting in an uppercase letter or holding `.`, but none holding `:` or `-`, which no identifier holds.
pub(super) fn is_component_name(name: &str) -> bool {
    (name.starts_with(char::is_uppercase) || name.contains('.')) && !name.contains([':', '-'])
}

/// Svelte's compiler renders an element of this name as a component: one [`is_component_name`] names, `<svelte:component>` and `<svelte:self>`.
pub(super) fn renders_component(name: &str) -> bool {
    is_component_name(name) || matches!(name, "svelte:component" | "svelte:self")
}

/// A name Svelte's compiler reads as an element's, a component's or a `svelte:` element's (`is_valid_element_name`, `regex_valid_component_name`),
/// leniently: a letter, then letters, digits, `-`, `.`, `_`, `:` or any non-ASCII character; a non-ASCII letter first for a component.
pub(super) fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || (!c.is_ascii() && c.is_alphabetic()))
        && chars.all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | ':' | '$') || !c.is_ascii()
        })
}
