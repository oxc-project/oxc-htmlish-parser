//! Astro's markup, start tags, attributes and raw text, as its compiler reads them:
//! JSX's fragments, names, type arguments and comments in tags,
//! expressions in attributes (`a={b}`, ``a=`b` ``, `{...a}`), and raw text closed at `</name` with anything after it.

use memchr::memchr2;

use super::*;

impl<'a> Builder<'a> {
    /// `<` followed by what can start markup, as at [`Self::at_markup`] but that `<>` is a fragment and `<?` text,
    /// as its compiler reads them.
    #[inline]
    pub(in crate::parser) fn astro_at_markup(&self, at: usize) -> bool {
        (is_tag_start(self.bytes, at)
            && !(self.byte(at + 1) == Some(b'/') && self.astro_at_void_end_tag(at))
            && self.byte(at + 1) != Some(b'?'))
            || self.bytes[at..].starts_with(b"<>")
    }

    /// The end tag at `at` (`</`) closes a void element, which makes it text (DIVERGENCES.md#void-element-end-tags).
    #[inline(never)]
    fn astro_at_void_end_tag(&self, at: usize) -> bool {
        self.void_end_tag(self.astro_end_tag_name_start(at))
    }

    /// Where an end tag's name starts after the `<` at `start`: past whitespace and JS comments, before the `/` and after it
    /// (`</ /* c */ p>`, `<// c⏎/p>`), as JSX reads them.
    fn astro_end_tag_name_start(&self, start: usize) -> usize {
        let slash = self.skip_js_trivia(start + 1);
        if self.byte(slash) == Some(b'/') { self.skip_js_trivia(slash + 1) } else { slash }
    }

    /// The markup at `pos`, where [`Self::astro_at_markup`] holds.
    pub(in crate::parser) fn astro_markup(&mut self) -> PResult<()> {
        let start = self.pos;
        match self.bytes[start + 1] {
            b'/' => {
                // Astro's compiler reads JS comments before a name or the end tag's `/` as JSX does
                // (`</* c */p>`, `<// c⏎p>`, `<// c⏎/p>`)
                let comment = matches!(self.byte(start + 2), Some(b'/' | b'*'));
                let slash = self.skip_js_trivia(start + 1);
                if self.byte(slash) != Some(b'/') {
                    return self.start_tag(slash);
                }
                let name_start = self.skip_js_trivia(slash + 1);
                // As in the HTML tokenizer, `</` without a name is a bogus comment (`</3>`),
                // but a name JS starts an identifier with (`</日本>`)
                if !comment
                    && self
                        .byte(name_start)
                        .is_some_and(|b| !is_js_identifier_start(b) && b != b'>')
                {
                    self.bogus_comment(2)
                } else {
                    self.end_tag(name_start)
                }
            }
            b'!' if self.starts_with_ci(start, "<!--") => self.comment(),
            // CDATA reads as any `<!` (DIVERGENCES.md#bogus-comments-and-cdata-in-astro)
            b'!' if self.starts_with_ci(start, "<!doctype") => self.doctype(),
            b'!' => self.bogus_comment(2),
            _ => self.start_tag(start + 1),
        }
    }

    /// Where the start tag's name at `at` ends.
    /// Astro's compiler reads a name of a JSX identifier's characters and `.`, `-` (`a.b`, `a-b`, `a$b`, `aé`):
    /// it ends at JS whitespace and at any other ASCII character, where an attribute or type arguments start
    /// (`<Ns:Comp />` is `Ns` with an attribute `:Comp`, `<C<T>>`).
    /// It means not to read a namespaced name (`withastro/oxc`'s `parse_astro_jsx_element_name`);
    /// the rest read as an attribute, and an end tag `</Ns:Comp>` failing where `<Ns:Comp>` passes, are by-products of that:
    /// at a bump, follow it if it reports `<Ns:Comp>` instead (which the differential shows as lenient, not as a failure)
    /// or reads the name whole (which it shows as a mismatch).
    pub(in crate::parser) fn astro_name_end(&self, mut at: usize) -> usize {
        while self.byte(at).is_some_and(|b| {
            !b.is_ascii() || b.is_ascii_alphanumeric() || matches!(b, b'$' | b'_' | b'.' | b'-')
        }) && self.js_ws_len(at) == 0
        {
            at += 1;
        }
        at
    }

    /// The type arguments and attributes of the start tag at `start` from `at` on, up to its `>` or `/>` (`true`), past which `at` ends.
    /// `written`, the name as written, runs through the type arguments (`C<T>`, comments before them too: `C /* c */ <T>`).
    /// Whitespace is JS's, though not inside a name or a value (DIVERGENCES.md#whitespace-in-tags).
    pub(in crate::parser) fn astro_attributes(
        &mut self,
        start: usize,
        at: &mut usize,
        written: &mut Span,
        attributes: &mut ArenaVec<'a, Attribute<'a>>,
    ) -> PResult<bool> {
        *at = self.skip_js_ws(*at);
        let open = self.skip_js_trivia(*at);
        if self.byte(open) == Some(b'<') {
            let Some(end) = self.type_arguments_end(open) else {
                return error(DiagnosticKind::UnterminatedStartTag, span(start, self.bytes.len()));
            };
            *written = span(written.start as usize, end);
            *at = self.skip_js_ws(end);
        }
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
                Some(b'/') if matches!(self.byte(*at + 1), Some(b'/' | b'*')) => {
                    self.start_tag_comment(start, *at)?
                }
                // As in every dialect but Vue's SFC (DIVERGENCES.md#quotes-in-attribute-names)
                Some(b'/' | b'"' | b'\'') => {
                    return error(DiagnosticKind::UnexpectedCharacterInTag, span(*at, *at + 1));
                }
                // A spread or shorthand attribute (`{...a}`, `{a}`)
                Some(b'{') => {
                    let (id, close, spread) = self.expression(*at, Place::Nameless)?;
                    let kind = if spread {
                        AttributeKind::AstroSpread(id)
                    } else {
                        AttributeKind::AstroExpression(id)
                    };
                    Attribute { name: span(*at, close + 1), value: None, kind }
                }
                Some(_) => self.astro_attribute(*at)?,
            };
            *at = self.skip_js_ws(attribute.span().end as usize);
            attributes.push(attribute);
        }
    }

    /// The named attribute at `start`.
    fn astro_attribute(&mut self, start: usize) -> PResult<Attribute<'a>> {
        // Astro's compiler reads a `=` or `}` as a name of its own (`<C =is:raw>` is `=` and `is:raw`),
        // and ends one at a brace (`<a x{b}>` is `x` and `{b}`)
        let name_end = if matches!(self.bytes[start], b'=' | b'}') {
            start + 1
        } else {
            self.until_ws_or(start + 1, |b| ends_attribute_name(b) || matches!(b, b'{' | b'}'))
        };
        // A quote right after a name is in it, to be reported, as in every oracle
        if matches!(self.byte(name_end), Some(b'"' | b'\'')) {
            return error(DiagnosticKind::UnexpectedCharacterInTag, span(name_end, name_end + 1));
        }
        let name = span(start, name_end);
        let (value, kind) = self.astro_attribute_value(name_end)?;
        Ok(Attribute { name, value, kind })
    }

    /// The value after the name ending at `name_end`, when a `=` follows, and an expression's kind.
    fn astro_attribute_value(
        &mut self,
        name_end: usize,
    ) -> PResult<(Option<AttributeValue>, AttributeKind<'a>)> {
        let eq = self.skip_ws(name_end);
        // Astro's compiler starts another attribute at a `=` right before a `=` or `>`
        // (`b==d` is `b`, then `=` valued `d`; `b=>` is `b` and `=`)
        if self.byte(eq) != Some(b'=') || matches!(self.byte(eq + 1), Some(b'=' | b'>')) {
            return Ok((None, AttributeKind::Plain));
        }
        let value_start = self.skip_ws(eq + 1);
        let value = match self.byte(value_start) {
            // An expression or a template literal (`a={b}`, ``a=`b` ``)
            Some(b @ (b'{' | b'`')) => {
                let quote = if b == b'{' { Quote::Brace } else { Quote::Backtick };
                let (id, close, _) = self.expression(value_start, Place::Value)?;
                let value = AttributeValue { span: span(value_start + 1, close), quote };
                return Ok((Some(value), AttributeKind::AstroExpression(id)));
            }
            Some(q @ (b'"' | b'\'')) => {
                let Some(close) = self.find(value_start + 1, self.bytes.len(), &[q]) else {
                    return error(
                        DiagnosticKind::UnterminatedAttributeValue,
                        span(value_start, self.bytes.len()),
                    );
                };
                AttributeValue { span: span(value_start + 1, close), quote: quote(q) }
            }
            // Astro's compiler ends it at a brace or `<` too (`a=b{c}`)
            _ => {
                let end = self.until_ws_or(value_start, |b| matches!(b, b'>' | b'{' | b'}' | b'<'));
                AttributeValue { span: span(value_start, end), quote: Quote::None }
            }
        };
        Ok((Some(value), AttributeKind::Plain))
    }

    /// The element's kind by its name `key` and `attributes`.
    pub(in crate::parser) fn astro_element_kind(
        &self,
        key: &str,
        attributes: &[Attribute<'_>],
    ) -> ElementKind {
        if key == "slot" && !attributes.iter().any(|a| a.name.slice(self.source) == "is:inline") {
            ElementKind::AstroSlot
        } else {
            ElementKind::astro_name(key)
        }
    }

    /// The content of the raw text element just opened (`start_tag`, its `name`), up to its end tag:
    /// Astro's compiler closes it at `</` and the name as written, whatever follows it (`</scriptx>`),
    /// and ends the tag at a `<` or `/` in an element, at its `>` outside one
    /// (DIVERGENCES.md#raw-text-end-tag-with-a-slash-or-less-than-sign).
    pub(in crate::parser) fn astro_raw_text(&mut self, start_tag: Span, name: &str) -> PResult<()> {
        let content_start = self.pos;
        let mut from = content_start;
        let close_start = loop {
            let Some(at) = self.find(from, self.bytes.len(), b"</") else {
                return error(DiagnosticKind::UnterminatedRawText, start_tag);
            };
            if self.bytes[at + 2..].starts_with(name.as_bytes()) {
                break at;
            }
            from = at + 1;
        };
        let name_end = close_start + 2 + name.len();
        // Without a `>` here, no later end tag has one either.
        let Some(gt) = self.find(name_end, self.bytes.len(), b">") else {
            return error(DiagnosticKind::UnterminatedRawText, start_tag);
        };
        if let Some(at) = memchr2(b'<', b'/', &self.bytes[name_end..gt]) {
            let at = name_end + at;
            return error(DiagnosticKind::UnexpectedCharacterInTag, span(at, at + 1));
        }
        self.close_raw_text(content_start, close_start, name.len(), gt);
        Ok(())
    }
}
