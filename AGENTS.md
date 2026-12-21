# AGENTS.md - AI Assistant Guide for oxc-htmlish-parser

A loose, span-faithful parser for htmlish (HTML, Vue, Angular, Svelte, and Astro), producing a typed AST.
It is the parsing layer for oxc's htmlish formatter (`oxc_formatter_htmlish`).

## The one rule

Parse behavior targets each dialect's oracle (not the spec), judged against its norm.

| Dialect | Oracle (the tree compared) | Norm (what reads the template; "without an error" means it reports none) |
| --- | --- | --- |
| html | `angular-html-parser` 10.13.0, with Prettier's options | WHATWG: parse5 8.1.1 reports its tokenizer's errors and a few of its tree builder's; the others are judged from the spec |
| xhtml | html's | html's, but an XML parser closes every element at `/>` |
| vue | `@vue/compiler-dom` 3.5.47 `parse`, in SFC mode | its `compile` of the root `<template>`'s content |
| angular | `@angular/compiler` 22.3.2 `HtmlParser`, its `parseTemplate`'s readings of `@for`, `@if`, `@defer`'s triggers, microsyntax and connected blocks, and its expression parser's of `{{ }}`, `[x]`, `[(x)]`, `(x)`, `*x`, `{{ }}` in an attribute's value, block parameters and `@let` (pipes, comments, an action's statements) | its `parseTemplate` |
| astro | `@astrojs/compiler-rs` 0.6.0 `parse` (its parser: `withastro/oxc` at `fda989c19`, the rev 0.6.0 pins), what it drops read as its error | its `transform` |
| svelte | `svelte/compiler` 5.61.0 `parse` (modern AST) | its `parse` (which reports the template's syntax errors; a `lang="ts"` component's code is TypeScript), its page for a token below |

- xhtml has no `probe` or differential entry: it reads as html but at `/>`, where it follows the oracle.
- A parse the oracle accepts may still fail to compile (a `<script>` in a Vue template): the norm's step is what "without an error" means.
  A warning (`[Vue warn]`) is no error.
- parse5 8.1.1 lacks WHATWG's customizable `<select>`, which keeps the markup in it: for `select`, the spec is the norm.
- A dialect with a compiler takes it as the oracle: what the compiler reads is what the template does.
  Prettier reads Vue and Angular with `angular-html-parser` too; where that differs from their compilers, the compiler wins.
  For Vue the differences are wholesale (`angular-html-parser` matches end tags case-sensitively, keeps HTML's implicit closing, and reports `{{ a<b }}`),
  for Angular the fork's own.
- HTML has no such compiler: browsers recover from any input, and an `.html` file is often a template whose source no browser reads.
  Prettier's parser is the oracle, and WHATWG the norm it is judged against.
- A compiler's oracle (Vue's, Angular's, Astro's, Svelte's) is its latest stable release: what a template does is what the compiler its users build with reads.
  HTML has none: its oracle follows Prettier's pin (3.10.1), the `angular-html-parser` it bundles,
  and parse5, which reports the norm's errors, is its latest release, the nearest to the spec.
  Prettier bundles no Vue, Astro or Svelte parser (`prettier-plugin-astro` uses `@astrojs/compiler-rs` too, `prettier-plugin-svelte` `svelte/compiler`), and its fork lags Angular's (10.13.0 is cut from 22.2).
- Svelte's compiler writes the markup it reads into the page as HTML. For a token only (never a tree: "Trees" holds),
  where it reads one by a by-product of its machinery (step 2's test: no test, issue or explicit code means it) and writes it as it read it,
  what the template does is what the page's HTML parser reads of it, the HTML tokenizer's reading the norm there:
  `<!x>`, an element `!x` to it, compiles to `<!x>…</!x>`, two bogus comments to the page.
  Each such reading is an entry showing the compiled output; everywhere else its `parse` is the norm.
- Angular's older releases still supported (active or LTS) must read the output as they read the input:
  - Ours reports an expression's error (`None`, printed as written) only where the caller, printing it as TS, would make it read otherwise:
    Angular's own syntax (pipes, `;`, `{{ }}`) and what a TS printer drops (`f(a,)`).
    The rest print as TS and read to Angular as they did (`{{ a++ }}`, an update being an action's only since 22.3, and `{{ a = b }}`).
  - A shape the latest reports that an older release reads is read only where it prints as written and moves no boundary (DIVERGENCES.md#attribute-names-starting-with-a-colon).
  A fix on an oracle's `main` is followed only as a `DIVERGENCES.md` entry citing it.

## Deciding a difference

A difference is ours against the oracle, or the oracle against the norm where ours follows the oracle (a keep, once weighed).
It is never matched by reflex.
Check every claim with `just probe <dialect> <source>` (ours, the oracle, the norm's errors, what browsers build, Prettier's output at the pin),
and back the entry with what it prints; `just probe all <source>` shows every dialect's reading, for step 4.
Only a difference a printer could carry into its output is a reading to decide;
one in how the AST holds a part printed as written (a node kind, a dropped part kept as text) is recorded as `representation`.
Decide a reading in order; the first step that applies settles it:

1. Would a printer working from the oracle's reading change what the norm reads? Follow the norm.
   - What the norm reads is its tokens (tags, comments, text, attributes), always, and its tree, as "Trees" says.
     Whitespace a printer adds or removes is the formatter's to judge (its whitespace rules), not a reading.
2. Does the oracle deviate from the norm by accident? Drop it.
   - Intent is backed by a test, a declared table entry, an issue or explicit code: keep.
   - Accident is a by-product of the machinery (a lookup that misses, a token left on a stack, a branch the norm has and the oracle lacks)
     with an unambiguous reading under the norm.
3. Does the norm read the input without an error, where the oracle reports one, or ours would by the reading another dialect has? Parse it, as the norm reads it.
   - An error is safe (the input is left as written), but a gap.
     Leaving one needs an entry for its cost: a rare shape, and a branch to read it.
4. Otherwise (the norm reports an error too, or several readings pass), a reading already followed wins over a new one, in this order:
   the norm's rule for a nearby valid shape (Angular's compiler closes a custom element at `/>`, so `<div/>` closes too),
   then "Trees" for trees, then the HTML tokenizer's for tokens.
   - It never overrides 1: a dialect reads a shape its own way where its compiler does (`{{ a<b }}` in Vue, `</ div>` in Vue and Angular).
   - Where that reading would let a printer alter what the user wrote (re-space a template's expression, drop a `/` or a `</br>`),
     the shape stays an error.
   - A reading made at a start tag holds for every continuation:
     Vue's compiler nests `<option>a<option>`, since `<option>a<option>b</option></option>` is valid there, so ours nests it too.

In Vue, Angular, Astro and Svelte the oracle is the norm: step 2 never applies, and a difference from the oracle is decided by 1, 3, 4 or `representation`.
The exception is a Svelte token its page is the norm for ("The one rule"), where step 2 drops the compiler's by-product.
An accident is still the oracle's reading there, but an Astro entry says whether its compiler means it or it is a by-product,
from its parser's source at the pinned rev (`withastro/oxc`), and names an open upstream fix that would change it:
a by-product may go away at the next bump.
When unsure which step applies, keep the oracle's reading: a drop needs grounds, a keep does not.

Every drop is an entry in `DIVERGENCES.md` naming the deciding step (`decided by:`), its fixtures (`fixture:`)
and (if the differential generates the shape) its `quirks` exemption in `tasks/differential/dialects.ts` (`runner:`).
`decided by:` is the step that settled the reading, `Trees`, or `representation`; a step 3 parse that keeps as text what the norm drops is `3, representation`.
A keep that was weighed goes in its last section, with the step that kept it, so that it is not reopened.
`cargo test` holds the file to this (`tests/divergences.rs`): the lines, the fixtures they name, the runner names against the quirks,
and every `DIVERGENCES.md#slug` the sources cite.
A gap left for its cost (step 3) is an entry in its dialect's section too (`decided by: 3, cost`, its fixture the input that errors);
one not parsed yet is in "The one rule" and the differential's `pending`.

### Bumping the oracles

Prettier's pin moves html's oracle: `angular-html-parser` follows its `package.json`.
The rest move with their own stable releases: `@vue/compiler-dom`, `@angular/compiler` (every minor, and a patch on its parsing paths),
`@astrojs/compiler-rs` (and the `withastro/oxc` rev it pins: an Astro entry citing an upstream fix is re-decided once the rev holds it),
`svelte` (its `phases/1-parse`), and parse5.
For an Angular minor, list the commits on its parsing paths (`ml_parser`, `expression_parser`, `r3_*`, `template_parser`) that the last one's patches lack
(`git log --cherry-pick --right-only v<old>...v<new>` in `angular/angular`): each shape it now reports or reads apart is read as above.

1. Bump `tasks/differential/package.json` (exact versions, excluded from Renovate) and the table above.
   Prettier's pin also moves the conformance corpus: update its version and commit in `tasks/conformance/run.ts` together and run `just conformance`.
2. Run `just differential` for every dialect, over several seeds, and `just differential-files` on local repos, with `NO_QUIRKS=1` too:
   a shape matches a whole file, so a new mismatch in a file it matches is exempted.
3. A quirk that no longer fires is an entry to re-decide: delete it when the oracle now reads as we do.
   A new mismatch is decided as above, never exempted by reflex.

## Trees

The tree is the written nesting, closed by the tag table (`src/parser/tags.rs`): void elements, raw text, implicit closing.
Step 1 holds a printer to a norm's tree only where the input has no parse error.

- Implicit closing follows the norm: WHATWG's optional end tags in HTML, Angular's table in Angular, Svelte's in Svelte (a start tag closing its direct parent, an ancestor's end tag the elements left open);
  Vue's and Astro's compilers close nothing implicitly (Astro and Svelte report an element left open).
  WHATWG's closers that would turn a written end tag into an error (`p` at `figure`: `<p><figure></figure></p>`) are left out, as in the oracle.
- What a norm inserts without a parse error (`html`, `head`, `body`, `tbody`) is not inserted:
  a printer adds no tags, so the norm inserts them into the output again.
  An end tag written for an inserted `html`, `head` or `body` is a node of its own after the content (DIVERGENCES.md#end-tags-of-omitted-html-head-and-body).
- What a norm rebuilds on a parse error (anything its tree builder does on one: foster parenting, the adoption agency, nested `a`,
  breaking out of foreign content) is not rebuilt, as in the oracle:
  a template's source is no page a browser reads, and the rebuilt tree is none of the template's.
  The written nesting is formatted as is, best effort.
- Broken structure is an error, as in the oracles; the parse stops at the first one:
  an unterminated start tag, or an unmatched end tag, which no open element takes or which would close one that cannot close implicitly
  (the `</b>` of `<b><i>x</b>`, where the adoption agency rebuilds).
  An implicit close never is: where an element closes changes the tree, not the source.

## Scope

- No cooked values: spans into the original source; entities are never decoded.
  An Angular expression's tokens are read as its compiler reads the text, a character reference as its character (`&quot;` a quote), their spans as written.
- Facts that need no formatting option belong here (whitespace around text, how a tag was written, directive parts and Angular binding and block kinds, `v-for`'s, `@for`'s, `@if`'s, `@defer`'s triggers' and Angular's microsyntax's splits, the blocks Angular connects to a primary one (`AngularBlock::connected`), an Angular expression's pipes (at its root and nested) and comment, an action's statements, `{{ }}` in Angular's attribute values, `ngNonBindable`'s content read as its compiler reads it (blocks, `@let` and `{{ }}` as text, attributes plain), what the compiler makes of an element (`ElementKind`: a root block, a component, Svelte's root-only meta element, Astro's custom element and slot), what Svelte's reads of the component apart from its fragment (`Root::svelte`) and Astro's names do (`ElementKind::is_astro_component_name`), an Astro spread, an attribute's (`AttributeKind::AstroSpread`) or a child's (`AstroExpression::spread`), an Astro expression's kind (`AstroExpressionKind`: markup, no code, a comma in no bracket), `pre`'s ignored first line break);
  formatter policy (CSS display, whitespace sensitivity) does not.
- What a consumer reads of JS's tokens where the host's syntax depends on them (a name an identifier can be, an Astro name written as JSX, `{" "}`'s space, a lone comment's text) is `js`'s:
  pure functions over the code the AST spans, which a formatter, knowing no JS, would otherwise write itself.
- No dependency on `oxc_parser` for now: expressions are spans.
  An expression ends where a JS lexer says (`src/parser/js.rs`), which reads a corpus of real files as its compiler does;
  Svelte's tags split their parts at what it sees in no bracket (`{#each}`'s last `as`, `{#await}`'s first `then` or `catch`, `{@const}`'s first `=`).
  A reading the lexer gets wrong must end in an error or in an expression whose code JS rejects, never in another tree a consumer could take as read,
  and is a divergence (DIVERGENCES.md#what-the-js-lexer-cannot-tell).
  A reported one is fixed in the lexer first (a bug, or more of the parser's context it works out, such as what a `)` closed),
  but never by reading a division as a regular expression where the lexer may misjudge one:
  a regular expression runs to the next `/`, which markup always holds (`<C/>`), so the misread drops markup without an error;
  only one that needs the grammar takes a parser-level reader from `oxc_parser` (the NOTE in `src/parser/astro/mod.rs`), a dependency then:
  Svelte's expressions hold no markup and need only its first API, Astro's its hook too.
  An Angular expression's JS structure (a conditional, what a pipe's parens are part of) is the caller's TS parse to read:
  ours reads only what `|` splits, which no JS parser does (its pipes, their spans and parens).
- A source built from a template (html-in-js) takes the caller's test for its placeholders (`ParserOptions::template_placeholder`).
  No oracle reads such a source, so it is no divergence; the differential never sets it.

## Testing

| Command | Covers |
| --- | --- |
| `cargo test` | error table (`src/parser/mod.rs`), AST snapshots + invariants (`tests/ast.rs`, `tests/check`), `DIVERGENCES.md` against what it names (`tests/divergences.rs`) |
| `just probe <html\|vue\|angular\|astro\|svelte\|all> <source>` | one input through every reader: ours (normalized, and raw where it differs), the oracle, the norm, browsers (html), Prettier at the pin (but Astro and Svelte) |
| `cargo insta review` | accept snapshot changes after an intentional AST change |
| `just differential <html\|vue\|angular\|astro\|svelte> [count] [seed]` | structural fuzz against the oracles (`angular-html-parser`, `@vue/compiler-dom`, `@angular/compiler`, `@astrojs/compiler-rs`, `svelte/compiler`) |
| `just differential-files <html\|vue\|angular\|astro\|svelte> <file>...` | the same comparison on real files |
| `just fuzz-panic <html\|vue\|angular\|astro\|svelte> [count] [seed]` | arbitrary UTF-8 inputs: no panic and no broken AST invariant (`tests/check`) |
| `just conformance [html\|vue\|angular]` | regenerate the corpus snapshots from Prettier's fixtures at its pin; review the diff |
| `just bench` | Criterion benchmarks for each dialect and an implicit-closing workload; CI measures them with Seabed |
| `just compare <html\|vue\|angular\|astro\|svelte> <rev> <file>...` | this tree against `<rev>` on real files: what now fails, parses, or reads differently |

First run: `npm ci --ignore-scripts` in `tasks/differential`.
CI (`.github/workflows`) runs format, check (including WebAssembly), test, clippy, doc, security, benchmarks and the corpus snapshots,
and `differential.yml` the fuzz for every dialect over seeds 0 to 2, and the panic fuzz for every dialect at seed 0.
`security.yml` runs `oxc-project/security-action` on workflow changes, and its dependency policy when `Cargo.lock` changes.
The conformance corpus is Prettier's HTML, Vue and Angular fixtures at its pin, fetched into the ignored `tasks/conformance/repos/`
(`just conformance-clone` fetches it, `just conformance-clean` removes it).
A snapshot counts oracle matches, errors, documented quirks and pending features per file; `--check` fails on any change to it.

- `tests/fixtures/<dialect>/*` parse as that dialect (`html`, `xhtml`, `vue`, `angular`, `astro`); one compact tree per fixture.
- Add a fixture when a change touches structure or facts.
- The differential compares a signature (`tasks/sig/src/main.rs`, mirrored in `tasks/differential/dialects.ts`);
  what it generates and fails on is in `run.ts`'s header.
  Each dialect is one entry in `dialects.ts`: oracle, normalizations, `quirks` (shapes in `DIVERGENCES.md`) and `pending` (not parsed yet).
  `NO_QUIRKS=1` shows exempted mismatches, `ALL=1` every failure, `ERRORS=1` the error messages by count.
- An Angular expression the oracle reports reads as `UNKNOWN`, which matches any of ours:
  the fuzz finds a `None` where Angular reads the code, never a reading where it reports one (a fixture pins that).
- A new reading adds its shapes to the dialect's fuzz tokens and runs with `NO_QUIRKS=1` too:
  a quirk's regex broad enough to match the new shape hides a wrong reading of it; narrow the regex.
- Before committing a change to how a shape is read, run `compare` (`--list <file>` for large corpora) on local repos:
  a file that parsed and now fails is a regression to explain, and a template language in `.html` (Nunjucks, Askama, ...)
  shows what a reading does to source a printer must not alter.
- Before pushing a change to a reading or to `dialects.ts`, run the fuzz as CI does: every dialect, `just differential <dialect> 5000 <seed>` for seeds 0 to 2.
  A new token changes every seed's inputs, which may reach a shape no earlier run did (one `main` already mismatches included).
- A new dialect (or oracle) also runs `differential-files` on a corpus of real files (`xargs -n` for thousands):
  the token soups never form some shapes real files hold, and an oracle's bugs show up there first.
  The recipes split paths at spaces: pass a list holding them to `run.ts` as is (`find … -print0 | xargs -0 node tasks/differential/run.ts <dialect> --files`).
