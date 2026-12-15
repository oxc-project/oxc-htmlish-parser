//! Elements: start and end tags, attributes, raw text content.

use memchr::{memchr, memchr2};

use oxc_allocator::ArenaBox;

use super::*;

impl<'a> Builder<'a> {
    pub(super) fn end_tag(&mut self) -> PResult<()> {
        let start = self.pos;
        // htm's `<//>` closes the innermost element; its name is the `/`
        let htm = self.rules.htm_closing && self.byte(start + 2) == Some(b'/');
        let name_start = self.end_tag_name_start(start);
        let name_end = if htm {
            start + 3
        } else if self.rules.svelte {
            self.svelte_name_end(name_start, false)
        } else {
            self.tag_name_end(name_start)
        };
        // As in the HTML tokenizer, the tag runs to its first `>`;
        // what follows the name is ignored (DIVERGENCES.md#end-tag-with-attributes).
        let Some(gt) = self.find(name_end, self.bytes.len(), b">") else {
            return error(DiagnosticKind::UnterminatedEndTag, span(start, self.bytes.len()));
        };
        // Svelte's compiler reads a name, whitespace and the `>`
        if self.rules.svelte && (name_end == name_start || self.skip_js_ws(name_end) != gt) {
            return error(DiagnosticKind::UnexpectedEndTag, span(start, gt + 1));
        }
        self.pos = gt + 1;
        let tag = EndTag {
            span: span(start, self.pos),
            name: span(name_start, name_end),
            ignored: self.ignored(name_end, gt),
        };
        let name = &self.source[name_start..name_end];

        let mut buf = [0; 16];
        let lowercase = tags::lowercase(name, &mut buf);
        let context = self.context();
        let html = context.namespace == Namespace::Html && !context.prefixed;
        if self.tag(name, lowercase, html, false).void {
            return error(DiagnosticKind::VoidEndTag, tag.span);
        }
        // Astro matches end tags as written; every other dialect case-insensitively
        let index = if htm {
            self.stack.len().checked_sub(1)
        } else if self.is_template_placeholder(name) {
            self.stack.iter().rposition(|open| {
                open.braced == Braced::No && self.is_template_placeholder(open.name)
            })
        } else if self.rules.exact_end_tags {
            self.stack.iter().rposition(|open| open.braced == Braced::No && open.name == name)
        } else {
            self.stack
                .iter()
                .rposition(|open| open.braced == Braced::No && open.name.eq_ignore_ascii_case(name))
        };
        let Some(index) = index else {
            if self.omitted_element_end(tag, lowercase) {
                return Ok(());
            }
            return error(DiagnosticKind::UnexpectedEndTag, tag.span);
        };
        if !self.close_omitted_above(index + 1, start) {
            return error(DiagnosticKind::UnexpectedEndTag, tag.span);
        }
        let open = self.stack.pop().expect("index < len");
        self.close(&open, Some(tag), start);
        Ok(())
    }

    /// The end tag of an `html`, `head` or `body` (`name`, lowercase) whose start tag is omitted,
    /// where WHATWG reads it without an error: a node of its own after the content
    /// (DIVERGENCES.md#end-tags-of-omitted-html-head-and-body).
    #[inline(never)]
    fn omitted_element_end(&mut self, tag: EndTag, name: &str) -> bool {
        if !self.rules.whatwg
            || self.base_parent != NodeId::DOCUMENT
            || !matches!(name, "html" | "head" | "body")
        {
            return false;
        }
        // A written `<html>` holds `head` and `body`
        let (keep, parent) = match self.stack.first() {
            Some(open) if name != "html" && open.name.eq_ignore_ascii_case("html") => (1, open.id),
            _ => (0, NodeId::DOCUMENT),
        };
        let mut before = std::iter::successors(self.nodes[parent.index()].first_child, |&id| {
            self.nodes[id.index()].next
        })
        .map(|id| &self.nodes[id.index()]);
        let valid = if name == "head" {
            // Nothing of the body yet
            self.stack.len() == keep
                && before.all(|node| match &node.kind {
                    NodeKind::Text(text) => text.is_whitespace_only(),
                    NodeKind::Element(el) => tags::is_head_content(el.key),
                    NodeKind::Comment(_)
                    | NodeKind::ConditionalComment(_)
                    | NodeKind::ConditionalStart(_)
                    | NodeKind::ConditionalEnd
                    | NodeKind::DocType(_) => true,
                    _ => false,
                })
        } else {
            // Once, before what follows the element's end; the open elements whose end tags may go close here
            let after: &[&str] = if name == "html" { &["html"] } else { &["html", "body"] };
            !before.any(|node| match &node.kind {
                NodeKind::Element(el) => after.contains(&el.key),
                NodeKind::EndTag(end) => {
                    after.iter().any(|n| end.name.slice(self.source).eq_ignore_ascii_case(n))
                }
                _ => false,
            }) && self.close_omitted_above(keep, tag.span.start as usize)
        };
        if valid {
            self.push(NodeKind::EndTag(ArenaBox::new_in(tag, &self.allocator)), tag.span);
        }
        valid
    }

    /// The start tag at `pos`, its name at `name_start`: right after the `<`, but in Astro's JSX (`< p>`).
    pub(super) fn start_tag(&mut self, name_start: usize) -> PResult<()> {
        let start = self.pos;
        // Astro's compiler reads a name of a JSX identifier's characters and `.`, `-` (`a.b`, `a-b`, `a$b`, `aé`):
        // it ends at JS whitespace and at any other ASCII character, where an attribute or type arguments start
        // (`<Ns:Comp />` is `Ns` with an attribute `:Comp`, `<C<T>>`).
        // It means not to read a namespaced name (`withastro/oxc`'s `parse_astro_jsx_element_name`);
        // the rest read as an attribute, and an end tag `</Ns:Comp>` failing where `<Ns:Comp>` passes, are by-products of that:
        // at a bump, follow it if it reports `<Ns:Comp>` instead (which the differential shows as lenient, not as a failure)
        // or reads the name whole (which it shows as a mismatch).
        let name_end = if self.rules.astro {
            let mut end = name_start;
            while self.byte(end).is_some_and(|b| {
                !b.is_ascii() || b.is_ascii_alphanumeric() || matches!(b, b'$' | b'_' | b'.' | b'-')
            }) && self.js_ws_len(end) == 0
            {
                end += 1;
            }
            end
        } else if self.rules.svelte {
            self.svelte_name_end(name_start, false)
        } else {
            self.tag_name_end(name_start)
        };
        let name = span(name_start, name_end);
        let name_str = name.slice(self.source);
        if self.rules.svelte && !svelte::is_name(name_str) {
            return error(DiagnosticKind::InvalidTagName, span(start, name_end.max(start + 1)));
        }
        // Svelte: a root `script` or `style`, whose attributes are static (no `{}`, no comments) and whose content it closes its own way
        let svelte_root_raw = self.rules.svelte
            && self.stack.is_empty()
            && self.base_parent == NodeId::DOCUMENT
            && matches!(name_str, "script" | "style");
        if self.at_sfc_root() && name_str.eq_ignore_ascii_case("html") {
            return Err(Stop::Html);
        }

        // Astro: the attributes' expressions are pushed from here, before the element
        let detached = self.nodes.len();
        let mut attributes = ArenaVec::new_in(&self.allocator);
        let mut at = self.skip_tag_ws(name_end);
        // Astro: the name as written runs through its type arguments (`C<T>`)
        let mut written = name;
        // (comments before them too: `C /* c */ <T>`)
        if self.rules.astro
            && let open = self.skip_js_trivia(at)
            && self.byte(open) == Some(b'<')
        {
            let Some(end) = self.type_arguments_end(open) else {
                return error(DiagnosticKind::UnterminatedStartTag, span(start, self.bytes.len()));
            };
            written = span(name_start, end);
            at = self.skip_tag_ws(end);
        }
        let self_closing = if self.rules.svelte {
            self.svelte_attributes(start, &mut at, &mut attributes, svelte_root_raw)?
        } else {
            loop {
                match self.byte(at) {
                    None => return error(DiagnosticKind::UnterminatedStartTag, span(start, at)),
                    Some(b'>') => {
                        at += 1;
                        break false;
                    }
                    Some(b'/') if self.byte(at + 1) == Some(b'>') => {
                        at += 2;
                        break true;
                    }
                    Some(b'/')
                        if (self.rules.angular || self.rules.astro)
                            && matches!(self.byte(at + 1), Some(b'/' | b'*')) =>
                    {
                        let comment = self.start_tag_comment(start, at)?;
                        at = self.skip_tag_ws(comment.name.end as usize);
                        attributes.push(comment);
                    }
                    // Vue's SFC tokenizer ends a start tag at `</` where an attribute could start (`<C a="b"</C>`)
                    Some(b'<') if self.rules.sfc && self.byte(at + 1) == Some(b'/') => break false,
                    // A quote where an attribute name starts is a template's expression leaking out of a value
                    // (`content="{{ f("-") }}"`): a printer would re-space it (DIVERGENCES.md#quotes-in-attribute-names).
                    // Vue's SFC tokenizer reads it as the name's first character.
                    Some(b) if b == b'/' || (!self.rules.sfc && matches!(b, b'"' | b'\'')) => {
                        return error(DiagnosticKind::UnexpectedCharacterInTag, span(at, at + 1));
                    }
                    // A spread or shorthand attribute (`{...a}`, `{a}`)
                    Some(b'{') if self.rules.astro => {
                        let (id, close, spread) = self.expression(at, Place::Nameless)?;
                        let kind = if spread {
                            AttributeKind::AstroSpread(id)
                        } else {
                            AttributeKind::AstroExpression(id)
                        };
                        attributes.push(Attribute { name: span(at, close + 1), value: None, kind });
                        at = self.skip_tag_ws(close + 1);
                    }
                    Some(_) => {
                        let attribute = self.attribute(at)?;
                        at = self.skip_tag_ws(attribute.span().end as usize);
                        attributes.push(attribute);
                    }
                }
            }
        };
        self.pos = at;

        // Angular reads a namespace prefix as its compiler does: `svg:rect` is an SVG `rect` (DIVERGENCES.md#namespace-prefixes)
        let (local, prefixed) = match self.angular_prefix(name_str) {
            Some((prefix, local)) => (local, Some(tags::namespace(prefix, Namespace::Html))),
            None => (name_str, None),
        };
        let mut buf = [0; 16];
        let lowercase = tags::lowercase(local, &mut buf);
        let key = if !self.rules.html || !local.bytes().any(|b| b.is_ascii_uppercase()) {
            local
        } else if lowercase.is_empty() {
            // Longer than every table entry: lowercased for the formatter's own tables
            let mut key = local.to_owned();
            key.make_ascii_lowercase();
            self.allocator.alloc_str(&key)
        } else {
            self.allocator.alloc_str(lowercase)
        };

        // The outermost open element this start tag closes, through omittable ones with `whatwg`
        // (`<li><p>a<li>`, `<tbody><tr><td>a<tbody>`; DIVERGENCES.md#implicit-end-tags);
        // in Angular none for a prefixed name, which its compiler looks up with the prefix (`:svg:div`).
        let mut closed = None;
        let mut end = if prefixed.is_some() { 0 } else { self.stack.len() };
        while let Some(index) = self.stack[..end].last().and_then(|open| open.look) {
            let open = &self.stack[index];
            if open.tag.closed_by.contains(&key) {
                closed = Some(index);
            }
            if !(self.rules.whatwg && open.omittable) {
                break;
            }
            end = index;
        }
        if let Some(index) = closed {
            self.close_down_to(index, start);
        }

        let inherited = self.context();
        let namespace = prefixed.unwrap_or_else(|| tags::namespace(key, inherited.namespace));
        let in_prefix = namespace == Namespace::Html && (prefixed.is_some() || inherited.prefixed);
        let html = namespace == Namespace::Html && !in_prefix;
        let tag = self.tag(name_str, lowercase, html, prefixed == Some(Namespace::Svg));
        let closes_now = tag.void
            || (self_closing
                && (self.rules.self_close_any
                    || namespace != Namespace::Html
                    || self.is_template_placeholder(name_str)));

        // Read where the element is, past the elements its start tag closes
        let mut non_bindable = inherited.non_bindable;
        if self.rules.angular && !inherited.non_bindable {
            for attribute in &mut attributes {
                non_bindable |= attribute.name.slice(self.source) == "ngNonBindable";
                // A start-tag comment is none
                if matches!(attribute.kind, AttributeKind::Plain)
                    && let Some(kind) = angular::attribute(
                        self.allocator,
                        self.source,
                        attribute.name,
                        attribute.value.map(|v| v.span),
                    )
                {
                    attribute.kind = AttributeKind::Angular(kind);
                }
            }
        }
        let v_pre = self.rules.vue
            && (inherited.v_pre
                || attributes.iter().any(|a| vue::is_v_pre(a.name.slice(self.source).as_bytes())));
        if self.rules.vue && !v_pre {
            for attribute in &mut attributes {
                let value = attribute.value.map(|value| value.span);
                if let Some(directive) =
                    vue::directive(self.allocator, self.source, attribute.name, value)
                {
                    attribute.kind =
                        AttributeKind::Vue(ArenaBox::new_in(directive, &self.allocator));
                }
            }
        }

        let sfc_block = self.at_sfc_root();
        let content = if closes_now {
            Content::Normal
        } else if self.rules.astro
            && attributes.iter().any(|a| a.name.slice(self.source) == "is:raw")
        {
            Content::Raw
        } else if sfc_block {
            if name_str == "template" && !has_non_html_lang(self.source, &attributes) {
                Content::Normal
            } else {
                Content::Raw
            }
        } else {
            tag.content
        };

        let kind = if sfc_block || svelte_root_raw {
            ElementKind::RootBlock
        } else if self.rules.svelte && svelte::renders_component(key) {
            ElementKind::Component
        } else if self.rules.astro
            && key == "slot"
            && !attributes.iter().any(|a| a.name.slice(self.source) == "is:inline")
        {
            ElementKind::AstroSlot
        } else if self.rules.astro {
            ElementKind::astro_name(key)
        } else {
            ElementKind::Html
        };

        let tag_span = span(start, at);
        let element = Element {
            name: written,
            key,
            namespace,
            attributes,
            start_tag: tag_span,
            self_closing,
            void: tag.void,
            content,
            kind,
            ignores_first_lf: tag.ignores_first_lf,
            leading_lf: false,
            end_tag: None,
        };
        let id = self.push(NodeKind::Element(ArenaBox::new_in(element, &self.allocator)), tag_span);
        if self.rules.astro {
            // The expressions' descendants have theirs
            for node in &mut self.nodes[detached..id.index()] {
                node.parent.get_or_insert(id);
            }
        }
        let omittable = tag.closed_by_parent || self_closing;
        let passed = self.rules.whatwg && omittable && tag.closed_by.is_empty();
        let look = if passed {
            self.stack.last().and_then(|below| below.look)
        } else {
            Some(self.stack.len())
        };
        let open = Open {
            id,
            name: name_str,
            braced: Braced::No,
            tag,
            omittable,
            look,
            context: Context {
                namespace: tags::children_namespace(local, namespace),
                v_pre,
                prefixed: in_prefix,
                non_bindable,
                math: inherited.math || name_str == "math",
                ..inherited
            },
        };
        if closes_now {
            self.close(&open, None, at);
            return Ok(());
        }
        self.stack.push(open);
        match content {
            Content::Normal => Ok(()),
            Content::Escapable if self.rules.svelte => self.svelte_textarea(tag_span),
            Content::Raw if self.rules.svelte => {
                self.svelte_raw_text(tag_span, name_str, svelte_root_raw)
            }
            // A Vue SFC block is read by Vue's SFC parser, and Angular's by its compiler, not a browser
            Content::Raw => {
                let script = !sfc_block && self.rules.script_escapes && lowercase == "script";
                self.raw_text(tag_span, local, false, script)
            }
            Content::Escapable => self.raw_text(tag_span, local, true, false),
        }
    }

    /// Angular and Astro: a comment where an attribute could start in the start tag at `tag_start`, `at` at its `/`:
    /// `//` up to the line break, which it may run past the `>` to (`<div a // c>`), its trailing whitespace left out;
    /// `/*` through `*/`.
    pub(super) fn start_tag_comment(&self, tag_start: usize, at: usize) -> PResult<Attribute<'a>> {
        let line = self.bytes[at + 1] == b'/';
        let end = if line {
            // Astro's at a JS line terminator, as in its expressions; Svelte's at a `\n` only
            let line_end = if self.rules.svelte {
                memchr(b'\n', &self.bytes[at + 2..]).map_or(self.bytes.len(), |i| at + 2 + i)
            } else if self.rules.astro {
                self.comment_end(at).unwrap_or(self.bytes.len())
            } else {
                let rest = &self.bytes[at + 2..];
                at + 2 + memchr2(b'\n', b'\r', rest).unwrap_or(rest.len())
            };
            self.trimmed(at, line_end).end as usize
        } else {
            let Some(close) = self.find(at + 2, self.bytes.len(), b"*/") else {
                return error(
                    DiagnosticKind::UnterminatedStartTag,
                    span(tag_start, self.bytes.len()),
                );
            };
            close + 2
        };
        let kind = if line { StartTagComment::Line } else { StartTagComment::Block };
        Ok(Attribute {
            name: span(at, end),
            value: None,
            kind: AttributeKind::StartTagComment(kind),
        })
    }

    fn attribute(&mut self, start: usize) -> PResult<Attribute<'a>> {
        // The first character is part of the name, `=` included, and `<` anywhere (as in browsers, DIVERGENCES.md#name-characters),
        // but in Angular, whose compiler reads a name it ends at once, empty (`<a =b>`; DIVERGENCES.md#equals-sign-before-an-attribute-name).
        // A quote ends it, to be reported, but in a Vue directive name, which takes quotes as Vue reads them
        // (DIVERGENCES.md#quotes-in-attribute-names).
        let name_end = if self.rules.angular && self.bytes[start] == b'[' {
            self.bracketed_name_end(start)
        } else if self.rules.angular && self.bytes[start] == b'=' {
            start
        } else if self.rules.astro && matches!(self.bytes[start], b'=' | b'}') {
            // Astro's compiler reads it as a name of its own (`<C =is:raw>` is `=` and `is:raw`)
            start + 1
        } else if self.rules.astro {
            // ... and ends one at a brace (`<a x{b}>` is `x` and `{b}`)
            self.until_ws_or(start + 1, |b| ends_attribute_name(b) || matches!(b, b'{' | b'}'))
        } else if self.rules.sfc && vue::is_directive_start(&self.bytes[start..]) {
            self.until_ws_or(start + 1, |b| matches!(b, b'>' | b'/' | b'='))
        } else {
            self.until_ws_or(start + 1, ends_attribute_name)
        };
        // A quote right after a name is in it, to be reported, as in every oracle
        if matches!(self.byte(name_end), Some(b'"' | b'\'')) {
            return error(DiagnosticKind::UnexpectedCharacterInTag, span(name_end, name_end + 1));
        }
        let name = span(start, name_end);
        let (value, kind) = self.attribute_value(name_end)?;
        Ok(Attribute { name, value, kind })
    }

    /// The value after the name ending at `name_end`, when a `=` follows, and an Astro expression's kind.
    fn attribute_value(
        &mut self,
        name_end: usize,
    ) -> PResult<(Option<AttributeValue>, AttributeKind<'a>)> {
        let eq = self.skip_ws(name_end);
        // Astro's compiler starts another attribute at a `=` right before a `=` or `>`
        // (`b==d` is `b`, then `=` valued `d`; `b=>` is `b` and `=`)
        if self.byte(eq) != Some(b'=')
            || (self.rules.astro && matches!(self.byte(eq + 1), Some(b'=' | b'>')))
        {
            return Ok((None, AttributeKind::Plain));
        }

        let value_start = self.skip_ws(eq + 1);
        // An expression or a template literal (`a={b}`, ``a=`b` ``)
        if self.rules.astro
            && let Some(b @ (b'{' | b'`')) = self.byte(value_start)
        {
            let quote = if b == b'{' { Quote::Brace } else { Quote::Backtick };
            let (id, close, _) = self.expression(value_start, Place::Value)?;
            let value = AttributeValue { span: span(value_start + 1, close), quote };
            return Ok((Some(value), AttributeKind::AstroExpression(id)));
        }
        let value = if let Some(q @ (b'"' | b'\'')) = self.byte(value_start) {
            let close = if self.rules.angular {
                angular::value_end(self.bytes, value_start + 1, q)
            } else {
                self.find(value_start + 1, self.bytes.len(), &[q])
            };
            let Some(close) = close else {
                return error(
                    DiagnosticKind::UnterminatedAttributeValue,
                    span(value_start, self.bytes.len()),
                );
            };
            let quote = quote(q);
            AttributeValue { span: span(value_start + 1, close), quote }
        } else {
            // Browsers (and Vue) end an unquoted value at whitespace or `>` only: `href=/a/b` and `src=a.png/` keep their slashes.
            // Angular's compiler ends it at `=` too (`b=c=d`), at a `/` right before `>`, which self-closes (`<cmp a=b/>`;
            // DIVERGENCES.md#unquoted-attribute-values), and where a start-tag comment starts (`a=b//c`).
            let value_end = if self.rules.angular {
                let end = self.until_ws_or(value_start, |b| matches!(b, b'>' | b'='));
                (value_start..end)
                    .find(|&i| {
                        self.bytes[i] == b'/'
                            && matches!(self.byte(i + 1), Some(b'/' | b'*' | b'>'))
                    })
                    .unwrap_or(end)
            } else if self.rules.astro {
                // Astro's compiler ends it at a brace or `<` too (`a=b{c}`)
                self.until_ws_or(value_start, |b| matches!(b, b'>' | b'{' | b'}' | b'<'))
            } else {
                self.until_ws_or(value_start, |b| b == b'>')
            };
            AttributeValue { span: span(value_start, value_end), quote: Quote::None }
        };
        Ok((Some(value), AttributeKind::Plain))
    }

    /// Content up to `</name>` (case-insensitive, but in Astro) as one text, `{{ }}` split when `escapable`;
    /// `script`: with the HTML tokenizer's script data escapes.
    fn raw_text(
        &mut self,
        start_tag: Span,
        name: &str,
        escapable: bool,
        script: bool,
    ) -> PResult<()> {
        let content_start = self.pos;
        let at_name = |at: usize| {
            self.starts_with_ci(at, name) && self.byte(at + name.len()).is_some_and(is_tag_name_end)
        };
        // Where the name of an end tag `</` at `at` closes starts: as in the HTML tokenizer, right after `</`,
        // and the tag ends as any end tag does; in Angular, whitespace may surround the name and `>` follows,
        // as its compiler reads it (DIVERGENCES.md#raw-text-end-tag).
        let closes = |at: usize| {
            // Astro's compiler closes at the name as written, whatever follows it (`</scriptx>`)
            if self.rules.astro {
                return self.bytes[at + 2..].starts_with(name.as_bytes()).then_some(at + 2);
            }
            if !self.rules.angular {
                return at_name(at + 2).then_some(at + 2);
            }
            let name_start = self.skip_ws(at + 2);
            (self.starts_with_ci(name_start, name)
                && self.byte(self.skip_ws(name_start + name.len())) == Some(b'>'))
            .then_some(name_start)
        };
        // A script's `</script>` inside `<!-- <script> … -->` is content
        // (DIVERGENCES.md#script-data-escapes):
        // 1 inside `<!--`, 2 past a `<script` there, until its `</script`; `-->` ends both.
        let mut escape = 0;
        // Vue reads an interpolation in RCDATA up to its `}}`, past the end tag too
        let vue_interpolation = escapable && self.rules.sfc && self.interpolates();
        let mut from = content_start;
        let (close_start, name_start) = loop {
            let rest = &self.bytes[from..];
            let found = if escape > 0 {
                memchr2(b'<', b'-', rest)
            } else if vue_interpolation {
                memchr2(b'<', b'{', rest)
            } else {
                memchr(b'<', rest)
            };
            let Some(at) = found.map(|i| from + i) else {
                return error(DiagnosticKind::UnterminatedRawText, start_tag);
            };
            from = at + 1;
            let rest = &self.bytes[at..];
            if vue_interpolation && rest.starts_with(b"{{") && !self.after_end_tag_prefix(at) {
                from = self.vue_interpolation_end(at, self.bytes.len())? + 2;
            } else if rest.starts_with(b"</")
                && let Some(name_start) = closes(at)
            {
                if escape < 2 {
                    break (at, name_start);
                }
                escape = 1;
            } else if script && escape == 0 && rest.starts_with(b"<!--") {
                escape = 1;
                // Its dashes may end it: `<!-->`.
                from = at + 2;
            } else if escape > 0 && rest.starts_with(b"-->") {
                escape = 0;
                from = at + 3;
            } else if escape == 1 && rest[0] == b'<' && at_name(at + 1) {
                escape = 2;
            }
        };
        let name_end = name_start + name.len();
        // Without a `>` here, no later end tag has one either.
        let Some(gt) = self.find(name_end, self.bytes.len(), b">") else {
            return error(DiagnosticKind::UnterminatedRawText, start_tag);
        };
        // Astro's compiler ends it at a `<` or `/` in an element, at its `>` outside one
        // (DIVERGENCES.md#raw-text-end-tag-with-a-slash-or-less-than-sign).
        if self.rules.astro
            && let Some(at) = memchr2(b'<', b'/', &self.bytes[name_end..gt])
        {
            let at = name_end + at;
            return error(DiagnosticKind::UnexpectedCharacterInTag, span(at, at + 1));
        }
        let close_end = gt + 1;
        if escapable && self.interpolates() {
            self.text(close_start, false)?;
        } else {
            self.push_text(content_start, close_start);
        }
        self.pos = close_end;
        let open = self.stack.pop().expect("pushed by start_tag");
        let end_tag = EndTag {
            span: span(close_start, close_end),
            name: span(name_start, name_end),
            ignored: self.ignored(name_end, close_end - 1),
        };
        self.close(&open, Some(end_tag), close_start);
        Ok(())
    }

    /// `[from, gt)` trimmed, when anything is left.
    pub(super) fn ignored(&self, from: usize, gt: usize) -> Option<Span> {
        Some(self.trimmed(from, gt)).filter(|span| !span.is_empty())
    }
}

/// `<template lang="pug">`: anything but no `lang`, `lang=""` and `lang="html"`.
fn has_non_html_lang(source: &str, attributes: &[Attribute<'_>]) -> bool {
    attributes.iter().any(|a| {
        a.name.slice(source) == "lang"
            && a.value.is_some_and(|v| !matches!(v.span.slice(source), "" | "html"))
    })
}
