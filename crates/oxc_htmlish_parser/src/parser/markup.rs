//! Markup other than elements: comments (IE conditional ones included), CDATA, doctype.

use oxc_allocator::ArenaBox;

use super::*;

impl Builder<'_> {
    pub(super) fn markup(&mut self) -> PResult<()> {
        let start = self.pos;
        match self.bytes[start + 1] {
            // Astro's compiler reads JS comments before a name or the end tag's `/` as JSX does
            // (`</* c */p>`, `<// c⏎p>`, `<// c⏎/p>`)
            b'/' if self.rules.astro && matches!(self.byte(start + 2), Some(b'/' | b'*')) => {
                let after = self.skip_js_trivia(start + 1);
                if self.byte(after) == Some(b'/') { self.end_tag() } else { self.start_tag(after) }
            }
            // As in the HTML tokenizer, `</` without a name right after it is a bogus comment (`</3>`);
            // htm's `<//>` aside (DIVERGENCES.md#end-tag-without-a-name).
            // Vue and Angular take whitespace before the name (`</ div>`, DIVERGENCES.md#end-tag-after-whitespace);
            // Astro's compiler a name JS starts an identifier with (`</日本>`).
            b'/' if self.byte(self.end_tag_name_start(start)).is_some_and(|b| {
                let name = if self.rules.astro {
                    is_js_identifier_start(b)
                } else {
                    b.is_ascii_alphabetic()
                };
                !name && b != b'>' && !(b == b'/' && self.rules.htm_closing)
            }) =>
            {
                self.bogus_comment(2)
            }
            b'/' => self.end_tag(),
            b'!' if self.starts_with_ci(start, "<!--") => self.comment(),
            // Astro's compiler reads CDATA as any `<!` (DIVERGENCES.md#bogus-comments-and-cdata-in-astro), Svelte's page too
            b'!' if !self.rules.astro
                && !self.rules.svelte
                && self.bytes[start..].starts_with(b"<![CDATA[") =>
            {
                let Some(close) = self.find(start + 9, self.bytes.len(), b"]]>") else {
                    return error(DiagnosticKind::UnterminatedCdata, span(start, start + 9));
                };
                self.pos = close + 3;
                self.push(NodeKind::Cdata, span(start, self.pos));
                Ok(())
            }
            b'!' if self.starts_with_ci(start, "<!doctype") => self.doctype(),
            b'!' => self.bogus_comment(2),
            b'?' => self.bogus_comment(1),
            _ => self.start_tag(start + 1),
        }
    }

    /// Svelte reads a comment, a doctype (its void `!doctype` element), an end tag, and a start tag at any other `<`;
    /// what else `<!` opens, and `</!`, a bogus comment, as the page's HTML parser reads what its compiler writes
    /// (`<!x>` and the `</!x>` closing it, DIVERGENCES.md#elements-named-with-an-exclamation-mark).
    pub(super) fn svelte_markup(&mut self) -> PResult<()> {
        let start = self.pos;
        match self.byte(start + 1) {
            Some(b'/') if self.byte(start + 2) == Some(b'!') => self.bogus_comment(2),
            Some(b'/') => self.end_tag(),
            Some(b'!') => self.markup(),
            _ => self.start_tag(start + 1),
        }
    }

    fn comment(&mut self) -> PResult<()> {
        let start = self.pos;
        let content_start = start + 4;
        // (DIVERGENCES.md#abruptly-closed-empty-comment)
        let abrupt = self.rules.abrupt_empty_comment;
        let (close, end) = match &self.bytes[content_start..] {
            [b'>', ..] if abrupt => (content_start, content_start + 1),
            [b'-', b'>', ..] if abrupt => (content_start, content_start + 2),
            // The first `>` after `--`, or `--!>` as browsers read it (DIVERGENCES.md#incorrectly-closed-comment)
            _ => {
                let mut from = content_start;
                loop {
                    let Some(gt) = self.find(from, self.bytes.len(), b">") else {
                        return error(
                            DiagnosticKind::UnterminatedComment,
                            span(start, content_start),
                        );
                    };
                    match &self.bytes[content_start..gt] {
                        [.., b'-', b'-'] => break (gt - 2, gt + 1),
                        [.., b'-', b'-', b'!'] if self.rules.bang_comment_end => {
                            break (gt - 3, gt + 1);
                        }
                        _ => from = gt + 1,
                    }
                }
            }
        };
        self.pos = end;
        let span = span(start, self.pos);
        let content = self::span(content_start, close);
        // Svelte reads a conditional comment as any other
        if !(self.rules.conditional_comments && self.conditional_comment(span, content)) {
            self.push(NodeKind::Comment(Comment { content, bogus: false }), span);
        }
        Ok(())
    }

    /// The three IE conditional comment shapes Prettier recognizes; `false` for any other comment.
    fn conditional_comment(&mut self, span: Span, content: Span) -> bool {
        let text = content.slice(self.source);
        let base = content.start as usize;

        let Some(rest) = text.strip_prefix("[if") else {
            let is_end =
                text.strip_prefix("<!").is_some_and(|endif| endif.trim_ascii_start() == "[endif]");
            if is_end {
                self.push(NodeKind::ConditionalEnd, span);
            }
            return is_end;
        };
        let Some(close) = rest.find(']') else { return false };
        let condition = self::span(base + 3, base + 3 + close);
        let Some(after) = rest[close + 1..].strip_prefix('>') else { return false };
        if after == "<!" {
            self.push(NodeKind::ConditionalStart(ConditionalStart { condition }), span);
            return true;
        }
        let Some(data) = after
            .strip_suffix("[endif]")
            .map(str::trim_ascii_end)
            .and_then(|d| d.strip_suffix("<!"))
        else {
            return false;
        };
        let data_start = base + 3 + close + 2;
        let data_end = data_start + data.len();
        let content = self::span(data_start, data_end);
        let comment = ArenaBox::new_in(
            ConditionalComment { condition, content, parsed: true },
            &self.allocator,
        );
        let id = self.push(NodeKind::ConditionalComment(comment), span);
        if !self.parse_within(id, data_start, data_end)
            && let NodeKind::ConditionalComment(comment) = &mut self.nodes[id.index()].kind
        {
            comment.parsed = false;
        }
        true
    }

    /// `<!x>` / `<?x>`: data up to the next `>`.
    fn bogus_comment(&mut self, prefix: usize) -> PResult<()> {
        let start = self.pos;
        let Some(close) = self.find(start + prefix, self.bytes.len(), b">") else {
            return error(DiagnosticKind::UnterminatedComment, span(start, start + prefix));
        };
        self.pos = close + 1;
        let content = span(start + prefix, close);
        self.push(NodeKind::Comment(Comment { content, bogus: true }), span(start, self.pos));
        Ok(())
    }

    fn doctype(&mut self) -> PResult<()> {
        let start = self.pos;
        let value_from = start + 9;
        let Some(close) = self.find(value_from, self.bytes.len(), b">") else {
            return error(DiagnosticKind::UnterminatedDocType, span(start, value_from));
        };
        self.pos = close + 1;
        let value = self.trimmed(value_from, close);
        if self.at_sfc_root() && value.slice(self.source) == "html" {
            return Err(Stop::Html);
        }
        self.push(NodeKind::DocType(DocType { value }), span(start, self.pos));
        Ok(())
    }
}
