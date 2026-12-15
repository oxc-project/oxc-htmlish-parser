//! Svelte's attributes: in braces (`{a}`, `{...a}`, `{@attach a}`), directives (`bind:value`), and values with `{}` in them.

use super::*;

impl<'a> Builder<'a> {
    /// An attribute in braces at `at` (`{`): `{a}`, `{...a}`, `{@attach a}`.
    fn svelte_braced_attribute(&mut self, at: usize) -> PResult<Attribute<'a>> {
        let from = self.skip_js_ws(at + 1);
        let rest = &self.bytes[from..];
        let (kind, from) = if rest.starts_with(b"@attach") {
            (SvelteBracedKind::Attach, self.svelte_require_ws(from + 7)?)
        } else if rest.starts_with(b"...") {
            (SvelteBracedKind::Spread, from + 3)
        } else {
            // An identifier only, for `a={a}`
            let end = self.svelte_identifier_end(from);
            let close = self.skip_js_ws(end);
            if end == from || self.byte(close) != Some(b'}') {
                return error(DiagnosticKind::InvalidAttribute, span(at, at + 1));
            }
            let braced = SvelteBraced { kind: SvelteBracedKind::Shorthand, code: span(from, end) };
            return Ok(Attribute {
                name: span(at, close + 1),
                value: None,
                kind: AttributeKind::SvelteBraced(braced),
            });
        };
        let (code, lexed) = self.svelte_code(at, from)?;
        Ok(Attribute {
            name: span(at, lexed.end + 1),
            value: None,
            kind: AttributeKind::SvelteBraced(SvelteBraced { kind, code }),
        })
    }

    /// The attributes of the start tag at `start` from `at` on, up to its `>` or `/>` (`true`), past which `at` ends:
    /// JS comments where an attribute could start (`// c` up to a `\n`), `{a}`, `{...a}`, `{@attach a}`, and named ones.
    /// `root_raw`: a root `script`'s or `style`'s, static: no comments and no braces, read as names.
    pub(in crate::parser) fn svelte_attributes(
        &mut self,
        start: usize,
        at: &mut usize,
        attributes: &mut ArenaVec<'a, Attribute<'a>>,
        root_raw: bool,
    ) -> PResult<bool> {
        // Its whitespace, as its compiler's `is_whitespace` reads it
        *at = self.skip_js_ws(*at);
        loop {
            let attribute = match self.byte(*at) {
                None => return error(DiagnosticKind::UnterminatedStartTag, span(start, *at)),
                Some(b'>') => {
                    *at += 1;
                    return Ok(false);
                }
                Some(b'/') if self.byte(*at + 1) == Some(b'>') => {
                    *at += 2;
                    return Ok(true);
                }
                Some(b'/') if !root_raw && matches!(self.byte(*at + 1), Some(b'/' | b'*')) => {
                    self.start_tag_comment(start, *at)?
                }
                // No name starts there (`<a / b>`, `<a "b">`, `<a =b>`)
                Some(b'/' | b'"' | b'\'' | b'=') => {
                    return error(DiagnosticKind::UnexpectedCharacterInTag, span(*at, *at + 1));
                }
                Some(b'{') if !root_raw => self.svelte_braced_attribute(*at)?,
                Some(_) => self.svelte_attribute(*at, root_raw)?,
            };
            *at = self.skip_js_ws(attribute.span().end as usize);
            attributes.push(attribute);
        }
    }

    /// The attribute at `start`: a name up to whitespace, `/`, `>`, a quote or `=` (a `{` in it too: `a{b}`), and its value.
    /// `root_raw`: a root `script`'s or `style`'s, whose value is static (its `read_static_attribute`): quoted, or up to whitespace or `>`.
    fn svelte_attribute(&mut self, start: usize, root_raw: bool) -> PResult<Attribute<'a>> {
        let name = span(start, self.svelte_name_end(start, true));
        let eq = self.skip_js_ws(name.end as usize);
        if self.byte(eq) != Some(b'=') {
            // A quote is no value (`a "b"`)
            if matches!(self.byte(eq), Some(b'"' | b'\'')) {
                return error(DiagnosticKind::UnexpectedCharacterInTag, span(eq, eq + 1));
            }
            // A root `script`'s or `style`'s are static: none is a directive
            let directive = if root_raw { None } else { self.svelte_directive(name)? };
            let kind = self.svelte_attribute_kind(directive, ArenaVec::new_in(&self.allocator));
            return Ok(Attribute { name, value: None, kind });
        }
        let value_start = self.skip_js_ws(eq + 1);
        if root_raw {
            let value = if let Some(q @ (b'"' | b'\'')) = self.byte(value_start) {
                let Some(close) = self.find(value_start + 1, self.bytes.len(), &[q]) else {
                    return error(
                        DiagnosticKind::UnterminatedAttributeValue,
                        span(value_start, self.bytes.len()),
                    );
                };
                AttributeValue { span: span(value_start + 1, close), quote: quote(q) }
            } else {
                let mut end = value_start;
                while self.byte(end).is_some_and(|b| b != b'>') && self.js_ws_len(end) == 0 {
                    end += 1;
                }
                if end == value_start {
                    return error(
                        DiagnosticKind::InvalidAttribute,
                        span(value_start, value_start + 1),
                    );
                }
                AttributeValue { span: span(value_start, end), quote: Quote::None }
            };
            return Ok(Attribute { name, value: Some(value), kind: AttributeKind::Plain });
        }
        let (value, expressions) = self.svelte_attribute_value(value_start)?;
        let directive = self.svelte_directive(name)?;
        // A directive's value is one `{}` and no text, but `style:`'s
        let one_expression = match expressions[..] {
            [only] => value.quote == Quote::Brace || only.span == value.span,
            _ => false,
        };
        if directive.as_ref().is_some_and(|d| d.kind != SvelteDirectiveKind::Style)
            && !one_expression
        {
            return error(DiagnosticKind::InvalidAttribute, span(value_start, value_start + 1));
        }
        let kind = self.svelte_attribute_kind(directive, expressions);
        Ok(Attribute { name, value: Some(value), kind })
    }

    /// [`AttributeKind::Svelte`] with a directive or a `{}`, [`AttributeKind::Plain`] with neither.
    fn svelte_attribute_kind(
        &self,
        directive: Option<SvelteDirective<'a>>,
        expressions: ArenaVec<'a, SvelteExpression>,
    ) -> AttributeKind<'a> {
        if directive.is_none() && expressions.is_empty() {
            return AttributeKind::Plain;
        }
        AttributeKind::Svelte(ArenaBox::new_in(
            SvelteAttribute { directive, expressions },
            &self.allocator,
        ))
    }

    /// The value at `value_start` (after `=` and whitespace), its `{}` read as Svelte's `read_sequence` reads them:
    /// a quoted one up to the quote outside them, an unquoted one up to `/>`, whitespace, a quote, `=`, `<`, `>` or a backtick;
    /// `a=/>` is the value `/`.
    fn svelte_attribute_value(
        &mut self,
        value_start: usize,
    ) -> PResult<(AttributeValue, ArenaVec<'a, SvelteExpression>)> {
        let mut expressions = ArenaVec::new_in(&self.allocator);
        if self.bytes[value_start..].starts_with(b"/>") {
            let value =
                AttributeValue { span: span(value_start, value_start + 1), quote: Quote::None };
            return Ok((value, expressions));
        }
        let quote = match self.byte(value_start) {
            Some(q @ (b'"' | b'\'')) => Some(q),
            _ => None,
        };
        let from = value_start + usize::from(quote.is_some());
        let mut at = from;
        let end = loop {
            let done = match quote {
                // Straight to the quote or the next `{`
                Some(q) => {
                    let Some(i) = memchr2(q, b'{', &self.bytes[at..]) else {
                        return error(
                            DiagnosticKind::UnterminatedAttributeValue,
                            span(value_start, self.bytes.len()),
                        );
                    };
                    at += i;
                    self.bytes[at] == q
                }
                None => match self.byte(at) {
                    None => {
                        return error(
                            DiagnosticKind::UnterminatedAttributeValue,
                            span(value_start, self.bytes.len()),
                        );
                    }
                    Some(b) => {
                        matches!(b, b'"' | b'\'' | b'=' | b'<' | b'>' | b'`')
                            || self.bytes[at..].starts_with(b"/>")
                            || self.js_ws_len(at) > 0
                    }
                },
            };
            if done {
                break at;
            }
            if self.bytes[at] == b'{' {
                let expression = self.svelte_value_expression(at)?;
                at = expression.span.end as usize;
                expressions.push(expression);
            } else {
                at += 1;
            }
        };
        let value = if quote.is_none()
            && let [only] = expressions[..]
            && (only.span.start as usize, only.span.end as usize) == (from, end)
        {
            AttributeValue { span: span(from + 1, end - 1), quote: Quote::Brace }
        } else {
            AttributeValue { span: span(from, end), quote: quote.map_or(Quote::None, super::quote) }
        };
        if value.span.is_empty() && value.quote == Quote::None {
            return error(DiagnosticKind::InvalidAttribute, span(value_start, value_start + 1));
        }
        Ok((value, expressions))
    }

    /// A `{}` in an attribute's value or a `textarea`, at `at`: an expression, but `{#` and `{@`, which Svelte reports there.
    pub(super) fn svelte_value_expression(&mut self, at: usize) -> PResult<SvelteExpression> {
        if matches!(self.byte(at + 1), Some(b'#' | b'@')) {
            return invalid(at);
        }
        let from = self.skip_js_ws(at + 1);
        let (code, lexed) = self.svelte_code(at, from)?;
        Ok(SvelteExpression { span: span(at, lexed.end + 1), code })
    }

    /// A directive's kind and parts, by its name (`bind:value`, `on:click|once`); `None` for a plain name.
    fn svelte_directive(&self, name: Span) -> PResult<Option<SvelteDirective<'a>>> {
        let source = name.slice(self.source);
        let Some((prefix, rest)) = source.split_once(':') else { return Ok(None) };
        let kind = match prefix {
            "animate" => SvelteDirectiveKind::Animate,
            "bind" => SvelteDirectiveKind::Bind,
            "class" => SvelteDirectiveKind::Class,
            "let" => SvelteDirectiveKind::Let,
            "on" => SvelteDirectiveKind::On,
            "style" => SvelteDirectiveKind::Style,
            "in" | "out" | "transition" => SvelteDirectiveKind::Transition,
            "use" => SvelteDirectiveKind::Use,
            _ => return Ok(None),
        };
        let mut parts = rest.split('|');
        let directive_name = parts.next().unwrap_or_default();
        if directive_name.is_empty() {
            return error(DiagnosticKind::InvalidAttribute, name);
        }
        let name_start = name.start as usize + prefix.len() + 1;
        let mut at = name_start + directive_name.len();
        let mut modifiers = ArenaVec::new_in(&self.allocator);
        for modifier in parts {
            modifiers.push(span(at + 1, at + 1 + modifier.len()));
            at += 1 + modifier.len();
        }
        Ok(Some(SvelteDirective {
            kind,
            name: span(name_start, name_start + directive_name.len()),
            modifiers,
        }))
    }

    /// Where a Svelte name ends at `at`, as its `read_tag_name` reads one: at whitespace, `/` or `>`,
    /// and an attribute's at a quote or `=` too.
    pub(in crate::parser) fn svelte_name_end(&self, mut at: usize, attribute: bool) -> usize {
        while let Some(b) = self.byte(at) {
            if matches!(b, b'/' | b'>')
                || (attribute && matches!(b, b'"' | b'\'' | b'='))
                || (b.is_ascii_whitespace() || b == 0x0B || (b >= 0x80 && self.js_ws_len(at) > 0))
            {
                break;
            }
            at += 1;
        }
        at
    }
}
