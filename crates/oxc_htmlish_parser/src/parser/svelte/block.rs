//! Svelte's blocks (`{#if a}` … `{:else}` … `{/if}`): their opening tags split into parts, their branches and closing tags,
//! and the patterns and type annotations in them.

use super::*;

impl Builder<'_> {
    /// `{#if a}`, `{#each …}`, `{#await …}`, `{#key a}`, `{#snippet …}`; `at` past the `#`.
    pub(super) fn svelte_block_open(&mut self, start: usize, at: usize) -> PResult<()> {
        let Some(block) = SvelteBlockKind::ALL
            .into_iter()
            .find(|block| self.bytes[at..].starts_with(block.name().as_bytes()))
        else {
            return invalid(start);
        };
        let from = self.svelte_require_ws(at + block.name().len())?;
        let (kind, close) = match block {
            SvelteBlockKind::If | SvelteBlockKind::Key => {
                let (code, lexed) = self.svelte_code(start, from)?;
                let kind = if block == SvelteBlockKind::If {
                    SvelteBranchKind::If { test: code }
                } else {
                    SvelteBranchKind::Key { expression: code }
                };
                (kind, lexed.end)
            }
            SvelteBlockKind::Each => self.svelte_each(start, from)?,
            SvelteBlockKind::Await => self.svelte_await(start, from)?,
            SvelteBlockKind::Snippet => self.svelte_snippet(start, from)?,
        };
        // The block, its first branch in it
        let id = self.push(
            NodeKind::SvelteBlock(SvelteBlock { kind: block, close: span(start, start) }),
            span(start, start),
        );
        self.open_svelte(id, Braced::Node);
        self.push_svelte_branch(start, close, kind);
        Ok(())
    }

    /// `expression as pattern, index (key)`, split as Svelte reads it:
    /// the expression up to the last `as` in no bracket (`xs as T[] as x` is `xs as T[]`), or the first `,` without one;
    /// the pattern an identifier or brackets, and its type annotation.
    fn svelte_each(&mut self, start: usize, from: usize) -> PResult<(SvelteBranchKind, usize)> {
        let lexed = self.js(from, start, None)?;
        let end = lexed.end;
        let expression_end = lexed.last_as.or(lexed.comma).unwrap_or(end);
        let expression = self.trimmed_js(from, expression_end);
        if expression.is_empty() {
            return invalid(start);
        }
        let mut at = expression_end;
        let mut pattern = None;
        if let Some(as_) = lexed.last_as {
            let pattern_start = self.svelte_require_ws(as_ + 2)?;
            let pattern_end = self.svelte_pattern_end(start, pattern_start, end)?;
            let pattern_end = self.svelte_type_annotation_end(pattern_end, end);
            pattern = Some(self.trimmed_js(pattern_start, pattern_end));
            at = self.skip_js_ws(pattern_end);
        }
        let mut index = None;
        if self.byte(at) == Some(b',') {
            let index_start = self.skip_js_ws(at + 1);
            let index_end = self.svelte_identifier_end(index_start);
            if index_end == index_start {
                return invalid(start);
            }
            index = Some(span(index_start, index_end));
            at = self.skip_js_ws(index_end);
        }
        let mut key = None;
        if self.byte(at) == Some(b'(') {
            // The rest is the key's parentheses: the lexer read them balanced up to the `}`
            let close = self.trimmed_js(at, end).end as usize - 1;
            if close <= at || self.bytes[close] != b')' {
                return invalid(start);
            }
            key = Some(self.trimmed_js(at + 1, close));
            at = end;
        }
        if at != end {
            return invalid(start);
        }
        Ok((SvelteBranchKind::Each(SvelteEach { expression, pattern, index, key }), end))
    }

    /// `expression`, `expression then pattern` or `expression catch pattern`:
    /// the first `then` or `catch` in no bracket after an operand ends the expression.
    fn svelte_await(&mut self, start: usize, from: usize) -> PResult<(SvelteBranchKind, usize)> {
        let lexed = self.js(from, start, None)?;
        let end = lexed.end;
        let expression = self.trimmed_js(from, lexed.then_catch.unwrap_or(end));
        if expression.is_empty() {
            return invalid(start);
        }
        let branch = match lexed.then_catch {
            None => None,
            Some(keyword) => {
                let (catch, keyword_end) =
                    (self.bytes[keyword] == b'c', self.skip_js_word(keyword));
                // `then}` and `then }` name no value (its `\s*}`)
                let pattern = if self.skip_js_ws(keyword_end) == end {
                    None
                } else {
                    let from = self.svelte_require_ws(keyword_end)?;
                    Some(self.svelte_branch_pattern(start, from, end)?)
                };
                Some(SvelteAwaitBranch { catch, pattern })
            }
        };
        Ok((SvelteBranchKind::Await { expression, branch }, end))
    }

    /// `name<type_parameters>(parameters)`: its parameters' `)` found by counting parentheses, strings unread, as Svelte finds it.
    fn svelte_snippet(&self, start: usize, from: usize) -> PResult<(SvelteBranchKind, usize)> {
        let name_end = self.svelte_identifier_end(from);
        if name_end == from {
            return invalid(start);
        }
        let mut at = self.skip_js_ws(name_end);
        let mut type_parameters = None;
        if self.byte(at) == Some(b'<') {
            let Some(end) = self.svelte_bracket_end(at) else { return invalid(start) };
            type_parameters = Some(self.trimmed_js(at + 1, end - 1));
            at = self.skip_js_ws(end);
        }
        if self.byte(at) != Some(b'(') {
            return invalid(start);
        }
        let mut depth = 0u32;
        let close = self.bytes[at..].iter().position(|&b| {
            match b {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            depth == 0
        });
        let Some(close) = close.map(|i| at + i) else { return invalid(start) };
        let end = self.skip_js_ws(close + 1);
        if self.byte(end) != Some(b'}') {
            return invalid(start);
        }
        let parameters = self.trimmed_js(at + 1, close);
        Ok((
            SvelteBranchKind::Snippet { name: span(from, name_end), type_parameters, parameters },
            end,
        ))
    }

    /// `{:else}`, `{:else if a}`, `{:then v}`, `{:catch e}`: ends the branch at the top of the stack and starts the next;
    /// `at` past the `:`.
    pub(super) fn svelte_block_branch(&mut self, start: usize, at: usize) -> PResult<()> {
        let Some((block, current, id)) = self.open_branch() else {
            return error(DiagnosticKind::UnexpectedBlockClose, span(start, start + 1));
        };
        let rest = &self.bytes[at..];
        let (kind, close) = match block {
            SvelteBlockKind::If | SvelteBlockKind::Each if rest.starts_with(b"else") => {
                // Not after `{:else}`, which only the last branch can be; `{:elseif}` is none
                let after_else = matches!(&self.nodes[current.index()].kind,
                    NodeKind::SvelteBranch(branch) if matches!(branch.kind, SvelteBranchKind::Else));
                if after_else || rest[4..].starts_with(b"if") {
                    return invalid(start);
                }
                let after = self.skip_js_ws(at + 4);
                if block == SvelteBlockKind::If && self.bytes[after..].starts_with(b"if") {
                    let from = self.svelte_require_ws(after + 2)?;
                    let (test, lexed) = self.svelte_code(start, from)?;
                    (SvelteBranchKind::ElseIf { test }, lexed.end)
                } else if self.byte(after) == Some(b'}') {
                    (SvelteBranchKind::Else, after)
                } else {
                    return invalid(start);
                }
            }
            SvelteBlockKind::Await if rest.starts_with(b"then") || rest.starts_with(b"catch") => {
                let catch = rest[0] == b'c';
                let keyword_end = at + if catch { 5 } else { 4 };
                // The block's branches so far, at most three
                let mut kinds = std::iter::successors(self.nodes[id.index()].first_child, |&id| {
                    self.nodes[id.index()].next
                })
                .filter_map(|id| match &self.nodes[id.index()].kind {
                    NodeKind::SvelteBranch(branch) => Some(branch.kind),
                    _ => None,
                });
                let seen = kinds.any(|kind| match kind {
                    SvelteBranchKind::Then { .. } => !catch,
                    SvelteBranchKind::Catch { .. } => catch,
                    SvelteBranchKind::Await { branch, .. } => {
                        branch.is_some_and(|b| b.catch == catch)
                    }
                    _ => false,
                });
                if seen {
                    return invalid(start);
                }
                // `{:then}` names no value, but `{:then }` is an error (its `eat('}')`, then a pattern)
                let (pattern, close) = if self.byte(keyword_end) == Some(b'}') {
                    (None, keyword_end)
                } else {
                    let from = self.svelte_require_ws(keyword_end)?;
                    let end = self.js(from, start, None)?.end;
                    (Some(self.svelte_branch_pattern(start, from, end)?), end)
                };
                let kind = if catch {
                    SvelteBranchKind::Catch { pattern }
                } else {
                    SvelteBranchKind::Then { pattern }
                };
                (kind, close)
            }
            _ => return invalid(start),
        };
        self.close_svelte(start);
        self.push_svelte_branch(start, close, kind);
        Ok(())
    }

    /// `{/if}`: closes the block at the top of the stack, `at` past the `/`; no element closes implicitly.
    pub(super) fn svelte_block_close(&mut self, start: usize, at: usize) -> PResult<()> {
        let unexpected = || error(DiagnosticKind::UnexpectedBlockClose, span(start, start + 1));
        let Some((block, _, id)) = self.open_branch() else { return unexpected() };
        let name = block.name();
        let end = self.skip_js_ws(at + name.len());
        if !self.bytes[at..].starts_with(name.as_bytes()) || self.byte(end) != Some(b'}') {
            return unexpected();
        }
        // The branch, then the block
        self.close_svelte(start);
        self.close_svelte(end + 1);
        if let NodeKind::SvelteBlock(block) = &mut self.nodes[id.index()].kind {
            block.close = span(start, end + 1);
        }
        self.pos = end + 1;
        Ok(())
    }

    /// Where the pattern at `at` ends, before `limit`: an identifier, or brackets (`{ a = 1 }`, `[a, b]`), as its `read_pattern` reads one.
    pub(super) fn svelte_pattern_end(
        &self,
        start: usize,
        at: usize,
        limit: usize,
    ) -> PResult<usize> {
        let end = match self.byte(at) {
            Some(b'{' | b'[') => self.svelte_bracket_end(at),
            _ => Some(self.svelte_identifier_end(at)).filter(|&end| end > at),
        };
        match end {
            Some(end) if end <= limit => Ok(end),
            _ => invalid(start),
        }
    }

    /// The pattern of a `then` or `catch`, from `from` up to the `}` at `end`: an identifier or brackets, and its type annotation.
    fn svelte_branch_pattern(&self, start: usize, from: usize, end: usize) -> PResult<Span> {
        self.svelte_pattern_end(start, from, end)?;
        Ok(self.trimmed_js(from, end))
    }

    /// Past a TypeScript type annotation at `at` (whitespace, `:`, the type), up to what in no bracket (`<>` one too) follows it:
    /// a `,`, a `=` (`{@const a: T = b}`), or a `(` after a name, a number, a string, `)`, `]`, `}` or `>` (an `{#each}`'s key;
    /// DIVERGENCES.md#a-numbers-type-annotation-read-as-a-call-in-each), but a type operator's (`keyof (A)`), whose operand it opens;
    /// `limit` without any, `at` without an annotation.
    pub(super) fn svelte_type_annotation_end(&self, at: usize, limit: usize) -> usize {
        let colon = self.skip_js_ws(at);
        if self.byte(colon) != Some(b':') {
            return at;
        }
        let mut depth = 0u32;
        let mut last = b':';
        let mut i = colon + 1;
        while i < limit {
            let b = self.bytes[i];
            match b {
                b'\'' | b'"' | b'`' => {
                    i = self.svelte_bracket_end(i).unwrap_or(limit);
                    last = b;
                    continue;
                }
                b'(' if depth == 0
                    && (matches!(last, b')' | b']' | b'}' | b'>' | b'\'' | b'"' | b'`')
                        || (is_js_identifier_part(last) && !self.after_type_operator(i))) =>
                {
                    return i;
                }
                b',' if depth == 0 => return i,
                b'=' if depth == 0 && self.byte(i + 1) != Some(b'>') => return i,
                b'(' | b'[' | b'{' | b'<' => depth += 1,
                b'>' if self.bytes[i - 1] == b'=' => {}
                b')' | b']' | b'}' | b'>' => depth = depth.saturating_sub(1),
                _ => {}
            }
            if self.js_ws_len(i) == 0 {
                last = b;
            }
            i += 1;
        }
        limit
    }

    /// The word before `at` (whitespace between) is a TypeScript keyword that takes a type or its argument after it,
    /// which no type is named; no member's name (`A.new`).
    fn after_type_operator(&self, at: usize) -> bool {
        let end =
            self.bytes[..at].iter().rposition(|b| !b.is_ascii_whitespace()).map_or(0, |i| i + 1);
        let start =
            self.bytes[..end].iter().rposition(|&b| !is_js_identifier_part(b)).map_or(0, |i| i + 1);
        start.checked_sub(1).is_none_or(|dot| self.bytes[dot] != b'.')
            && matches!(
                &self.bytes[start..end],
                b"asserts"
                    | b"extends"
                    | b"import"
                    | b"infer"
                    | b"is"
                    | b"keyof"
                    | b"new"
                    | b"readonly"
                    | b"typeof"
                    | b"unique"
            )
    }

    /// Past what opens at `at`, as Svelte's `match_bracket` and `match_quote` find its end:
    /// a bracket, `{`, `[` and `(` nested (`<` and `>` for a `<`, an arrow's `>` aside);
    /// a string; a template literal, its `${}`'s brackets matched. Strings and template literals in brackets are skipped.
    fn svelte_bracket_end(&self, at: usize) -> Option<usize> {
        /// What is open: brackets (the outermost ones, or a `${}`'s), by depth, or a template literal's text.
        #[derive(Clone, Copy)]
        enum Frame {
            Brackets(u32),
            Template,
        }
        let angle = self.bytes[at] == b'<';
        let mut frames = vec![Frame::Brackets(0)];
        let mut i = at;
        while let Some(&b) = self.bytes.get(i) {
            let outer = frames.len() == 1;
            match frames.last_mut()? {
                Frame::Template => match b {
                    b'\\' => i += 1,
                    b'`' => {
                        frames.pop();
                    }
                    b'$' if self.byte(i + 1) == Some(b'{') => {
                        frames.push(Frame::Brackets(1));
                        i += 1;
                    }
                    _ => {}
                },
                Frame::Brackets(depth) => match b {
                    b'\'' | b'"' => {
                        // Up to the same quote, escapes skipped
                        i += 1;
                        loop {
                            match *self.bytes.get(i)? {
                                b'\\' => i += 1,
                                c if c == b => break,
                                _ => {}
                            }
                            i += 1;
                        }
                    }
                    b'`' => frames.push(Frame::Template),
                    b'<' if angle && outer => *depth += 1,
                    b'>' if angle && outer && self.bytes[i - 1] != b'=' => *depth -= 1,
                    b'{' | b'[' | b'(' if !(angle && outer) => *depth += 1,
                    b'}' | b']' | b')' if !(angle && outer) => *depth = depth.saturating_sub(1),
                    _ => {}
                },
            }
            i += 1;
            if matches!(frames.last(), Some(Frame::Brackets(0))) {
                if frames.len() == 1 {
                    return Some(i);
                }
                // A `${}` closed: back in its template literal's text
                frames.pop();
            }
        }
        None
    }

    /// The branch at the top of the stack, open: its block's keyword, the branch, and the block.
    fn open_branch(&self) -> Option<(SvelteBlockKind, NodeId, NodeId)> {
        let open = self.stack.last().filter(|open| open.braced == Braced::SvelteBranch)?;
        let block = self.nodes[open.id.index()].parent?;
        match self.nodes[block.index()].kind {
            NodeKind::SvelteBlock(b) => Some((b.kind, open.id, block)),
            _ => None,
        }
    }

    /// A branch whose opening tag runs from `start` through the `}` at `close`, in the block at the top of the stack,
    /// opened for its content.
    fn push_svelte_branch(&mut self, start: usize, close: usize, kind: SvelteBranchKind) {
        let open = span(start, close + 1);
        let branch = ArenaBox::new_in(SvelteBranch { kind, open }, &self.allocator);
        let id = self.push(NodeKind::SvelteBranch(branch), open);
        self.open_svelte(id, Braced::SvelteBranch);
        self.pos = close + 1;
    }
}
