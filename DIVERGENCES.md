# Divergences from the oracles

The oracles and their norms are AGENTS.md's "The one rule":
`angular-html-parser` for html (WHATWG the norm), `@vue/compiler-dom`'s SFC parse for vue, `@angular/compiler` for angular,
`@astrojs/compiler-rs` for astro, `svelte/compiler` for svelte.

Each entry is a place where we deliberately do not read as the oracle does: its heading names the concern, `Ours:` says what we do,
and the rest what the oracle does and why, with the input that shows it.
`decided by:` names the step of AGENTS.md's "Deciding a difference" that settled it, `Trees`, or `representation`.
`fixture:` names the fixtures under `crates/oxc_htmlish_parser/tests/fixtures/` that pin it.
`runner:` names the shape `tasks/differential/dialects.ts` exempts (some only in mutated inputs and files, where whole-tag tokens do not limit them);
entries without one are never generated there.
`cargo test` checks these lines (`tests/divergences.rs`).
Entries are grouped by the dialects they apply to.
The keeps that were weighed close the file.

## All dialects

### Name characters

Ours: `<` and `=` are part of tag names, attribute names and Vue directive arguments, as in the HTML tokenizer (quotes too, in tag names):
`<p=e>` is an element named `p=e`, `<a<C />` one named `a<C`, and `<div <span>` a `div` with an attribute named `<span`;
but in Astro, whose compiler ends a tag name at a character no JSX name holds, as ours does (`<Ns:Comp/>` is `Ns` with an attribute `:Comp`; `<C<T>>` and `<C <T>>` start type arguments).
`angular-html-parser` reports these (or splits off an attribute without a name), and Vue a `<` in a plain attribute name.
Angular's compiler ends a tag name at `= < ' "` too, reading the rest as attributes or text (`<div=a=b>` is a `div`), or reports it;
printed as written, the name reads to Angular as it did.
Astro's compiler ends an attribute name at a `<` (`<a b<=c>` is `b`, then `<` valued `c`), a by-product of JS tokens,
and a member name across whitespace, as JSX does (`<Card . Icon/>` is `Card.Icon`, ours `Card` with attributes `.` and `Icon`);
printed as written, the name reads to Astro as it did.
No valid template uses them, and reading them as browsers do keeps every dialect on one rule.
`decided by: 3 for tag names in HTML (the tokenizer reads them without an error), 4 for the rest, representation in Astro`
`fixture: html/markup.html`, `fixture: vue/template.vue`, `fixture: astro/markup.astro`
`runner: punctuation in a name`

### End tag without a name

Ours: `</` without a name after it (past whitespace, in Vue and Angular) opens a bogus comment, as in the HTML tokenizer and Vue (`</3>`, `</=x>`); htm's `<//>` aside, in HTML.
`angular-html-parser` and Angular's compiler report it.
Vue's comment content skips whitespace after `</` (`</ 3>`); ours is the raw data.
`</` and whitespace before a name is HTML's "End tag after whitespace".
`decided by: 4`
`fixture: vue/bogus-and-foreign.vue`
`runner: </ whitespace`

### Script data escapes

Ours: a `<script` after `<!--` in a script hides the next `</script>` (until `-->`), as in the HTML tokenizer:

```html
<script><!-- document.write("<script src=a.js></script>"); --></script>
<!-- angular-html-parser, Vue, Angular: the script closes inside the string, then an unexpected </script> error; ours (browsers): one script -->
```

Valid HTML that Prettier errors on.
Vue's compiler reports any script in a template, and the shared reading follows browsers;
Angular and Astro read a script as their compilers do, up to its first end tag.
Vue SFC blocks are the exception: Vue's SFC parser reads them, not a browser, and they end at their first end tag.
`decided by: 3 in HTML, 4 in Vue`
`fixture: html/raw-text.html`, `fixture: angular/compiler-readings.html`
`runner: script escape`

## HTML and Angular

### Unquoted attribute values

Ours: they end at whitespace or `>`, as in browsers and Vue; in Angular, a `/` right before `>` self-closes the element,
and a start-tag comment (`//`, `/*`) ends one, as Angular's compiler reads it (`<a b=c//d⏎>`).
`angular-html-parser` also ends them at `/ ' " = <`.

```html
<a href=/foo/bar>x</a>
<!-- angular-html-parser: error -->
<img src=a.png/>
<!-- angular-html-parser: src="a.png", self-closed; ours (browsers): src="a.png/" -->
```

Prettier prints the second as `src="a.png"`, another URL (`oxc_formatter_htmlish`'s DIVERGENCES.md#unquoted-value-with-slash).
Angular's compiler ends every unquoted value at `/`, so the only valid template with one is `<cmp a=b/>` (or `<cmp a=/>`), which depends on it
(the Angular team keeps that reading, angular/angular#68804); it ends one at `=` too (`<a b=c=d>`), and Angular reads both so.
At the other characters, or any other `/`, Angular reports it; ours keeps the shared reading.
`decided by: 1 in HTML (3 for the values angular-html-parser reports), 4 in Angular`
`fixture: html/self-closing.html`, `fixture: angular/unquoted-value-self-closing.html`
`runner: unquoted value with a quote or =`

### End tag case

Ours: end tags match case-insensitively, as in browsers and Vue.
`<DIV></div>` is an error in `angular-html-parser` and Angular's compiler (they compare names as written).
`decided by: 3 in HTML, 4 in Angular`
`fixture: html/basic.html`

### Character references

Ours: not validated; text and values are never decoded here, so they are plain text, as browsers read them (with a parse error).
An Angular expression in a value or a text is read with its references decoded, as its compiler reads it, its spans as written.
`&unknown;` and malformed numeric references are errors in `angular-html-parser` and Angular's compiler.
`decided by: 4`
`fixture: html/basic.html`

### End tag with attributes

Ours: an end tag runs to its first `>`, as in the HTML tokenizer (and Vue): what follows the name is ignored, and `</div foo>` closes the `div`.
`angular-html-parser` and Angular's compiler report it.
`decided by: 4`
`fixture: html/markup.html`

### Void element end

Ours: a void element closes before anything that follows it.
`angular-html-parser` and Angular's compiler keep a void element on their stack until the next token.
A doctype right after it becomes its child, and in Angular an ICU expression,
and a start tag right after it cannot implicitly close the void element's parent.
Prettier prints such an ICU inside a void element with its end tag (`<br >{a, select, x {X}}</br/>`), which Angular reports.

```html
<th><img src=x><td>
<!-- angular-html-parser, Angular: td inside th; ours (browsers): th, td siblings -->
```

In Angular the output keeps the tags, so Angular nests them the same way again;
what a printer adds between them is whitespace-only text, which Angular drops.
`decided by: 2 in HTML (a token left on a stack), 4 in Angular`
`fixture: html/implicit-close.html`, `fixture: angular/implicit-close.html`, `fixture: angular/icu.html`
`runner: doctype after void`, `runner: implicit close after void`, `runner: ICU after void`

## HTML

Vue, Angular and Astro read the shapes below as their compilers do.

### End tag after whitespace

Ours: `</` and whitespace open a bogus comment, as browsers read it: `<div>a</ div>b` is a `div` holding `a`, a comment and `b`.
`angular-html-parser` reads `</ div >` as an end tag, as Vue's, Angular's and Astro's compilers do.
Prettier prints it `</div>`, which closes the `div` there (`oxc_formatter_htmlish`'s DIVERGENCES.md#end-tag-with-space-is-comment).
`decided by: 1`
`fixture: html/markup.html`, `fixture: vue/compiler-readings.vue`, `fixture: angular/compiler-readings.html`, `fixture: astro/markup.astro`
`runner: </ whitespace`

### Incorrectly closed comment

Ours: a comment closes at `--!>` too, as in the HTML tokenizer: `<!-- a --!> b -->` is the comment ` a `, then the text ` b -->`.
`angular-html-parser` reads on to the next `-->`, as Vue's, Angular's and Astro's compilers do (and Svelte).
`decided by: 2 (the fork has no branch for it)`
`fixture: html/markup.html`, `fixture: vue/compiler-readings.vue`, `fixture: angular/compiler-readings.html`, `fixture: astro/markup.astro`
`runner: --!>`

### Abruptly closed empty comment

Ours: `<!-->` and `<!--->` are empty comments, as in the HTML tokenizer and Vue.
`angular-html-parser` reads on to the next `-->`, as Angular's and Astro's compilers do.

```html
<!-->a-->
<!-- angular-html-parser, Angular, Astro: one comment holding ">a"; ours (browsers, Vue): an empty comment, then the text "a-->" -->
```

`decided by: 2`
`fixture: html/markup.html`, `fixture: angular/compiler-readings.html`, `fixture: astro/markup.astro`
`runner: empty comment`

### Raw text end tag

Ours: raw text closes only at `</` followed right away by its name, as in the HTML tokenizer and Vue, so `</ script>` inside a script is content.
`angular-html-parser` allows whitespace between `</` and the name of the end tag that closes raw text, as it does in any end tag, and so does Angular's compiler.

```html
<style>a</ style><style>b</style>
<!-- angular-html-parser, Angular: two styles; ours (browsers, Vue): one style holding "a</ style><style>b" -->
```

Prettier prints the first end tag `</style`, which closes the style there for browsers.
The end tag then runs to its first `>`, as any end tag does (`</script foo>` closes the script).
Astro's compiler closes it at `</` and its name as written, whatever follows the name (`</scriptx>` closes the script, its `x` ignored), and so does ours.
`decided by: 1`
`fixture: html/raw-text.html`, `fixture: angular/compiler-readings.html`, `fixture: astro/markup.astro`
`runner: raw text end after whitespace`

### Equals sign before an attribute name

Ours: `<a =b>` is an attribute named `=b`, as in browsers.
`angular-html-parser` reads an empty name with the value `b`, as Angular's compiler does;
Astro's compiler reads a name `=` of its own, then `b`.
Prettier prints it `<a ="b">`, an attribute named `="b"` to browsers.
`decided by: 1`
`fixture: html/markup.html`, `fixture: astro/markup.astro`
`runner: = starts an attribute name`

### Whitespace in tags

Ours: tab, LF, FF, CR and space, as the HTML tokenizer has it; in Angular and Astro also what their compilers read as whitespace there.
`angular-html-parser` also treats NBSP and the controls U+000E–U+001F as whitespace inside tags, as Angular's compiler does.
Astro's compiler treats JS whitespace (VT, NBSP, BOM, the Unicode spaces and line separators) as whitespace after a tag name and between attributes,
but not in an attribute name or an unquoted value (`<a b␠c>` has one attribute `b␠c`); ours reads them as it does.
Prettier prints `<div␠class="x">` (`␠` a NBSP) as `<div class="x">`, a `div` to browsers, which read an element named `div␠class="x"`.
`decided by: 1`
`fixture: html/markup.html`, `fixture: angular/compiler-readings.html`, `fixture: astro/start-tags.astro`

### `foreignObject` children

Ours: HTML, as in browsers and Angular's compiler.
`angular-html-parser` declares `preventNamespaceInheritance` on `foreignObject`,
but the case-insensitive lookup (`foreignobject`) misses the entry, so its children stay SVG.
Angular's compiler looks the exact name up first; the fork's case-insensitive lookup is the accident.
`decided by: 2`
`fixture: html/self-closing.html`

### SVG `title`

Ours: it holds markup, the declared intent, as browsers read it.
`angular-html-parser`'s tag table declares SVG `title` as parsable data (only the HTML `title` is escapable raw text),
but its tokenizer never applies it, as in Angular's compiler (but for an explicit `svg:` prefix, angular/angular#40259).

```html
<svg><title><b>t</b></title></svg>
<!-- angular-html-parser, Angular: title holds the text "<b>t</b>"; ours: title holds a b element -->
```

`decided by: 2`
`fixture: html/raw-text.html`, `fixture: angular/compiler-readings.html`
`runner: svg title`

### Namespace prefixes

Ours: a `prefix:` is part of the element name: `<html:style>` and `<svg:rect>` are unknown HTML elements, with markup inside, as in browsers.
`angular-html-parser` reads `<html:style>` as `style` in the HTML namespace and `<svg:rect>` as an SVG `rect`, as Angular's compiler does
(a component template outside `<svg>` writes SVG elements so);
the compiler ends the raw text at `</style>`, the local name, which Angular reads with ours (`<html:style>x</style>`),
where the fork ends it at `</html:style>`, which the compiler reports.
Prettier lays them out as the elements the prefix names (`oxc_formatter_htmlish`'s DIVERGENCES.md#prefixed-script-style).

```html
<p><html:style><b>x</b></html:style></p>
<!-- angular-html-parser, Angular: a style element holding the text "<b>x</b>"; ours: html:style holding a b element -->
```

`decided by: 1`
`fixture: html/namespace-prefix.html`, `fixture: angular/compiler-readings.html`, `fixture: angular/namespace-prefixes.html`
`runner: namespace prefix`

### Self-closing non-void elements

Ours: `/>` on a non-void HTML element is ignored, as in browsers (they keep it on void and foreign, SVG / MathML, elements).
The written `/>` is kept as `Element::self_closing`.
Prettier passes `canSelfClose: true`, so every element self-closes.
In XHTML, which an XML parser may read, ours follows it: XML closes every element at `/>` too.

```html
<div />after</div>
<!-- Prettier: <div/> then text "after", then an unexpected </div> error -->
<!-- ours: div containing "after" -->
```

Prettier re-indents what follows `<pre />`, which is `pre` content to browsers (`oxc_formatter_htmlish`'s DIVERGENCES.md#pre-content-without-end-tag).
`decided by: 1`
`fixture: html/self-closing.html`
`runner: /> on non-void`

### Elements left open by an ignored self-close

Ours: an ancestor's end tag closes them, as in browsers (with a parse error).
`angular-html-parser` lets an ancestor's end tag close only the `closedByParent` set (`p`, `li`, `td`, ...).
Since the previous entry leaves `<my-el />` open, that set alone would make the common shape below an error.

```html
<div><my-el /></div>
<!-- ours: my-el closes at </div>, without an end tag -->
```

`decided by: 4`
`fixture: html/self-closing.html`

### Bracketed attribute names

Ours: a `>` ends the tag, as in browsers; in Angular, a name opened with `[` runs while its brackets are open, `>` included, as its compiler reads it.
`angular-html-parser` reads Angular's bracketed names in HTML too; Prettier passes no option to turn it off.
Angular templates rely on it for Tailwind's arbitrary variants (`[class.[&>svg]:w-4]`).
`decided by: 2`
`fixture: html/markup.html`, `fixture: angular/bracketed-attribute.html`
`runner: bracketed attribute name`

### Implicit end tags

Ours: WHATWG's optional end tags, since browsers build an HTML page from its source.
`angular-html-parser`'s table misses some; it is Angular's compiler's, which builds Angular's DOM, so Angular keeps it.

- `tr` also closes at `tbody` and `tfoot` (we insert no `tbody`), `option` and `optgroup` at `hr`;
  `caption` and `colgroup` close at what may follow them in a table, `body` at its parent's end tag.
- A start tag closes through the elements above it that may go without an end tag:
  `<li><p>a<li>`, `<tr><td>a<tr>`; `angular-html-parser` looks at the direct parent only.
- An ancestor's end tag closes `head` and `body`: `<html><body>x</html>` is an error in `angular-html-parser`.

```html
<table><tr><td>a<tr><td>b</table>
<!-- angular-html-parser: the second tr inside the first td; ours (browsers): two rows -->
```

WHATWG's start tags that close an element the oracle keeps open are not followed where a written end tag would then be an error
(AGENTS.md "Trees"):

- `p` does not close at `details`, `dialog`, `figcaption`, `figure`, `menu` or `search`: `<p><figure></figure></p>` parses.
- `head` closes only at `<body>`, not at everything it cannot hold:
  real pages put elements there before an explicit `</head>` (a browser moves them to the body).

So `<p>a<figure>`, and `<head><title>t</title><p>` with both `</head>` and `<body>` omitted,
read the second element inside the first, though both are valid HTML.
Both are blocks to a browser either way, so the whitespace a printer adds between them renders nothing.
`decided by: 2`
`fixture: html/implicit-close.html`
`runner: WHATWG optional end tags`

### End tags of omitted `html`, `head` and `body`

Ours: the end tag of an `html`, `head` or `body` whose start tag is omitted is a node of its own (`NodeKind::EndTag`),
where WHATWG reads it without an error, at the document's top level:

- `</head>` after head content only (`title`, `meta`, ...), nothing else open but a written `html`;
- `</body>` and `</html>` past the open elements whose end tags may go (`p`, `li`, ...), which close there;
- once, before what follows the element's end (a second `</body>`, or `</body>` after `</html>`, is an error).

`angular-html-parser` reports them: the elements are not in its tree to close.

```html
<!doctype html><title>t</title></head><p>x</body></html>
<!-- angular-html-parser: error; ours: doctype, title, </head>, p, </body>, </html> -->
```

The rest is read as before: content after `</body>`, which WHATWG puts back into the body with an error, follows it.
In a conditional comment's content, which no browser parses, they stay an error.
`decided by: 3`
`fixture: html/omitted-element-end-tags.html`

## Angular

### Blocks without a body

Ours: a block without a body ends at its parameters, as every other span ends at the construct's last delimiter (`>`, `{`, `;`, `)`);
the whitespace after it is a text.
`angular-html-parser` and Angular's compiler read the whitespace after the parameters into a block's start (it may precede the `{`),
so a fallthrough `@case` takes the whitespace up to the next `@case` into its span.

```html
@switch (a) { @case (1) @case (2) {x} }
<!-- Angular: "@case (1) ", then "@case (2) {x}"; ours: "@case (1)", the text " ", then "@case (2) {x}" -->
```

`decided by: representation`
`fixture: angular/blocks.html`
`runner: fallthrough case`

### `{{ }}` in a value split as written

Ours: a value's `{{ }}` end at the first `}}` outside quotes as written, where Angular's compiler splits the decoded value (`splitInterpolation`):
a `}}` in a quote a reference spells ends ours, and references spelling `{{ }}` are text to ours.

```html
<p title="{{ &quot;}}&quot; }}"></p>
<!-- Angular: an interpolation of "}}"; ours: one of ` &quot;` it reports, so the value prints as written -->
```

`decided by: 3, cost`
`fixture: angular/compiler-readings.html`

### Inside an ICU case

Ours: a case's content never starts a block or `@let`, as Angular's lexer reads text there,
and its elements inherit the namespace around the expression.
Angular's lexer starts them where a token starts (right after the case's `{` and whitespace, or after markup),
and builds a case's content apart, its elements in the HTML namespace.

```html
{a, select, x { @let y = 1; z}}
<!-- Angular: a @let declaration, then the text " z"; ours: the text " @let y = 1; z" -->
```

A block there is an error in Angular (the case's `}` closes the case, not the block); ours reads its `{` as an ICU expression.
Printed as written, the output reads to Angular as the input did.
`decided by: representation`
`fixture: angular/icu.html`
`runner: @let in an ICU case`

### How Angular's AST holds a node

Ours: every node as written: a doctype, a CDATA section, a comment's raw content,
and what `<!` or `<?` opens without a comment or CDATA as a bogus comment up to its `>`, as in the HTML tokenizer (`<!x>`, `<?xml ?>`).
It keeps the whitespace at the start of an ICU case as text, and leaves the trailing whitespace out of a `//` start-tag comment.
Angular's compiler drops doctypes, and reads `<!x>` as one, and processing instructions (`<?xml ?>`); it reads CDATA as text, trims a comment,
names `@else   if` and `@default   never` with one space,
skips the whitespace at the start of an ICU case, and keeps it at the end of a `//` start-tag comment.
A microsyntax key's span is its source (`els- e`, `'trackBy'`);
Angular's is its start and the length of its name, joined without whitespace and quotes (`els-`, `'trackB`).
Printed as written, the output reads to Angular as the input did.
`decided by: representation`
`fixture: angular/compiler-readings.html`, `fixture: angular/blocks.html`, `fixture: angular/icu.html`, `fixture: angular/start-tag-comments.html`, `fixture: angular/microsyntax.html`

### Block names read by prefix

Ours: `else if` and `default never` are the whole name, whitespace between the words aside.
Angular's compiler matches them by prefix (`/^else[^\S\r\n]+if/`, `/^default[^\S\r\n]+never/`) and compiles a typo:
`@else iffy (b) {}` is an `@else if`, and `@default nevermore;` a `@default never;`.
Ours reads the first as a block named `else iffy`, printed as written, which Angular reads as it did;
the second is an error (`IncompleteBlock`), as a shape no template means and none of the local corpora holds.

```html
@if (a) {x} @else iffy (b) {y}
@switch (a) { @case (1) {x} @default nevermore; }
<!-- Angular: an @else if, and a @default never; ours: a block named "else iffy", and an error -->
```

`decided by: representation for else if, 3, cost for default never`
`fixture: angular/blocks.html`, `fixture: angular/default-never-prefix.html`

### Self-closing native elements

Ours: `/>` closes any element.
Angular's compiler closes void, custom and foreign elements so, and reports the rest (`<div/>`):
ours takes its rule for custom elements to native ones, as Vue and Prettier (`canSelfClose: true`) read them too.
`decided by: 4 (the norm's rule for a nearby valid shape)`
`fixture: angular/compiler-readings.html`

### Attribute names starting with a colon

Ours: an attribute name may start with `:`, as the HTML tokenizer reads one and Angular's compiler did before 22.3.
Since 22.3 (angular/angular@225d60031485306c20dc88a6a6783ed75b70b0a2) it reports one: `Attribute names cannot start with a colon`.
Printed as written, the output reads to every Angular version as the input did: 22.2, which Angular still supports, reads it, and 22.3 reports it again.

```html
<div :foo="1"></div>
<!-- Angular 22.3: an error; ours: an attribute named ":foo" -->
```

`decided by: 4 (the HTML tokenizer's for tokens)`
`fixture: angular/attribute-names.html`

## Vue

### HTML pages

Ours: a root `<html>` or `<!doctype html>` makes the file an HTML page, not an SFC, as Prettier reads a Vue file:
it parses with HTML rules (`{{ }}` and directives stay Vue).
Vue reads such a root element as a custom block holding raw text, which nothing compiles, so formatting the page changes no output.
`decided by: 4 (an HTML page reads as the html dialect does)`
`fixture: vue/html-page.vue`
`runner: html page`

### Directive names without an argument in `v-pre`

Ours: `v-bind:="p"` under `v-pre` is a plain attribute named `v-bind:`, as written.
Vue names it `v-bind`, without the colon, and drops its value; printed as written, the output reads to Vue as the input did.
`decided by: representation`
`fixture: vue/directives.vue`
`runner: directive without argument in v-pre`

### Bogus comments

Ours: kept as comments, as all content: what `<!` or `<?` opens without a comment or CDATA is a bogus comment up to its `>`,
as in the HTML tokenizer (`<!x>`, `<?x?>`, `<!- c -->`).
Vue drops it, reads some as text (`<!- c -->`, `<! />`), and reads `<!>` on to a later `>`.
Printed as written, the output reads to Vue as the input did.
`dialects.ts` reads the ones Vue drops as their source text in our signature.
`decided by: representation`
`fixture: vue/bogus-and-foreign.vue`, `fixture: vue/template.vue`
`runner: bogus comment`

## Vue and Astro

### Void element end tags

Ours: an end tag of a void element (`</br>`) is text, kept as written: `a</br>b` is the text `a</br>b`.
Vue drops the tag and joins the text around it (`ab`);
Astro's compiler drops the rest of the component after it at the root, as after any end tag no element takes (a by-product, which withastro/oxc#13 would report),
and reports it inside an element.
Its characters stay in ours, where a printer breaks a line only at whitespace (in `</br >` too), which Vue condenses as before.
HTML and Angular report it (the last section).
`decided by: 3, representation`
`fixture: vue/compiler-readings.vue`, `fixture: astro/markup.astro`
`runner: </br>`

## Astro and Svelte

### What the JS lexer cannot tell

Ours: an error, or an expression whose code JS rejects, where the expression lexer reads a token as its compiler's parser does not:
a `/` after a block's `}` is a division (`{(() => { if (a) {} /x}/.test(s) })()}`),
a `<` in a type is markup (`{xs.map((f: <T>(x: T) => T) => <p/>)}`), and a keyword is one where it names a variable (`{yield < b}`).
Astro's and Svelte's compilers parse the JS, which tells them apart.
A `}` the lexer takes from a token the compiler reads (a regular expression's, as in the first) is one too many, so it ends the expression at an earlier `}`, the rest text (DIVERGENCES.md#a-brace-no-expression-takes; Svelte's text too):
the compiler's parser has a bracket open there, so JS rejects the code.
Svelte's tags split at what the lexer sees in no bracket (`{#each}`'s last `as`, `{#await}`'s first `then` or `catch`),
which a misread bracket moves the same way: into code JS rejects.
A split word comes where no operand goes, which a misjudged operand moves too.
Nor does it tell a type argument's `<` or `,`, which Svelte's acorn reads: `{#each f<A, B>(x), i}` splits at the first `,`, into code JS rejects or an error.
But a keyword naming a variable reads a division as a regular expression, which may take a line comment's `//` and end the expression at a `}` in it: another tree, not an error (`{yield /2 // }⏎}`);
only `yield` and `await` can name one, which the strict module Astro compiles a component to reserves, so no file that builds does.
No real file seen holds them.
Svelte's tags hold no markup, so a division read as a regular expression there runs to the next `/` in the code, or reports one unterminated.
Telling a block from an object as acorn's tokenizer does would misjudge a function's, a class's or a type's `}` without the grammar
(`{async function() {} / <C/>}`, `{x as keyof {a: 1} / <C/>}`), reading the division after it as a regular expression,
which runs to the next `/` and so takes the markup's (`<C/>`): another tree, not an error;
a parser-level reader (the NOTE in `src/parser/astro/mod.rs`) would read them all.
`decided by: 3, cost`
`fixture: astro/lexer-gaps.astro`, `fixture: astro/lexer-gaps-type.astro`, `fixture: astro/lexer-gaps-keyword.astro`, `fixture: svelte/lexer-gaps.svelte`

## Astro

Most of the compiler's readings below are by-products of its parser (`withastro/oxc` at the pinned rev), not readings it means:
a path that steps over a token with the JS lexer and does not go back to reading JSX children leaves the text after it to the root's recovery,
which skips it to the next `<` ("If we get something unexpected, try to continue").
An entry says which it is; one the open withastro/oxc#13 would change says so too, for the next bump of the oracle.

### Bogus comments and CDATA in Astro

Ours: what `<!` opens without a comment, a CDATA section included, is a bogus comment up to its `>`, as in the HTML tokenizer (`<!x>`, `<![CDATA[a]]>`);
`<?` opens nothing, as Astro reads it (`<?xml ?>` is text).
Astro's compiler reads the same span as a doctype, and reports it inside an element (`<p><!x></p>`), where ours reads it as at the root;
in an expression's markup it skips it, and one opening an expression's code it reads as code, the rest up to the `}` as the markup's text (`{<!x}`), where ours reads it all as code.
A by-product: four paths read `<!`, each its own way.
Printed as written, the output reads to Astro as the input did.
`dialects.ts` reads them as doctypes in our signature.
`decided by: representation`
`fixture: astro/markup.astro`
`runner: <! opening an expression`

### Text after a self-closed script

Ours: text, kept as written: `<script/>a<b>` is a script, the text `a`, then a `b`.
Astro's compiler drops the text up to the next `<`, and reports it inside an element instead (`<p><script/>a</p>`); printed as written, the output drops it again.
A by-product of stepping over the `>` with the JS lexer; withastro/oxc#13 would keep the text.
`decided by: 3, representation`
`fixture: astro/markup.astro`
`runner: text after <script/>`

### A brace no expression takes

Ours: text, kept as written: `a}b` is the text `a}b`, and `<p>a}b</p>` a `p` holding it;
in an expression's markup, an error, as in JSX (`{a && <p>x}</p>}`).
Astro's compiler drops the `}` with the text after it up to the next `<` at the root, and reports it inside an element.
A by-product of the root's recovery, which skips what it does not expect; withastro/oxc#13 would read it as text where no expression is open, as ours does.
`decided by: 3, representation`
`fixture: astro/stray-brace.astro`

### Source the compiler drops

Ours: an error: an end tag no open element takes (`<p>a</p></p><b>after</b>`), an unterminated comment.
Astro's compiler drops the rest of the component after the end tag, without an error,
an unterminated comment through its first `>` and the text after it, or to the end,
and a JS comment between an expression's sibling chunks, which ours reads as JS, the next sibling with it (`{a && <p/> /* c */ <b/>}`).
By-products: the root has no check for an end tag no element takes, and the comment's recovery leaves the text after it to the root's;
the JS comment it means, as JS trivia (kept in its `comments`).
withastro/oxc#13 would report the end tag.
Reading so would drop the source from the output.
`dialects.ts` reads a drop as the compiler's error, but a void element's end tag and the text after `<script/>`.
`decided by: 4 (the shared reading; the compiler's would drop source)`
`fixture: astro/stray-end-tag.astro`, `fixture: astro/unterminated-comment.astro`

### Quotes and slashes in start tags

Ours: an error, as in the other dialects (DIVERGENCES.md#quotes-in-attribute-names, DIVERGENCES.md#slash-in-a-start-tag).
Astro's compiler reads a quote as part of an attribute name (`<a b"c>`), a `/` before a `=` as an attribute named `/` (`<a c/=d>`),
and a `/` before whitespace and a `>` as the end of a self-closing start tag, dropping the element's end tag (`<a / >x</a>`).
The quote is meant; `/=` is a by-product of JS tokens (one token, which the attribute loop does not stop at);
`/ >` is JSX's start tag, the end tag dropped as in DIVERGENCES.md#source-the-compiler-drops.
Rare shapes, which reading as the compiler does would take a branch each for.
`decided by: 3, cost`
`fixture: astro/quote-in-attribute-name.astro`, `fixture: astro/slash-in-start-tag.astro`
`runner: quote in an attribute name`, `runner: slash in a start tag`

### Raw text without its end tag

Ours: an error, as an element without its end tag is (`<p><script><div>x</div></p>`).
In an element, Astro's compiler reads the element empty and the markup after it as markup, dropping the whitespace before that markup (`<p><script> <div/></p>`),
and reports text after it (`<p><script>a</p>`); outside one, it reports it.
The compiler's reading is a by-product of its raw text path, which takes the next two tokens as the end tag's `</` without checking that `</name` was found; withastro/oxc#13 would report it.
A rare shape, which reading as the compiler does would take a branch for, and a printer would print with an end tag the compiler then reads.
`decided by: 3, cost`
`fixture: astro/raw-text-without-end-tag.astro`
`runner: raw text without its end tag`

### An attribute's expression without JS

Ours: kept as written (`<a {}>`, `<a {/* c */}>`), an `AttributeKind::AstroExpression` with an empty or comment-only `code`.
Astro's compiler drops it; printed as written, the output drops it again.
`dialects.ts` drops it from our signature.
`decided by: representation`
`fixture: astro/attribute-expressions.astro`

### A start-tag comment's trailing whitespace

Ours: a `//` start-tag comment leaves out the whitespace before its line break, as in Angular (`<a // c  ⏎>`):
one span rule for `StartTagComment::Line` in every dialect.
Astro's compiler keeps it in the comment's span; printed, the comment reads to Astro as it did.
`dialects.ts` trims it from the oracle's signature.
`decided by: representation`
`fixture: astro/start-tags.astro`

### Type arguments its TypeScript parser recovers from

Ours: type arguments end at the first `>` that closes their `<`, outside strings, comments and `=>`;
an invalid type a `>` ends early leaves the rest of the tag, which may be an error (`<C<(a: T) > U>/>`).
Astro's compiler reads them with its TypeScript parser, whose recovery reads on past such a `>` (`C` with `<(a: T) > U>`).
A by-product of that parser, which takes the `>` as a function type's `=>`: upstream oxc fixed it (oxc-project/oxc#26529), and the compiler reads them as ours once its fork takes the fix.
No valid template holds them, and reading them so needs a TypeScript parser.
`decided by: 3, cost`
`fixture: astro/invalid-type-arguments.astro`
`runner: invalid type arguments`

### Raw text end tag with a slash or less-than sign

Ours: an error, a `<` or `/` between a raw text element's end tag name and its `>` (`</script/>`, `</scriptx<b>`).
Astro's compiler ends the end tag there inside an element, reading the rest as text (`<p><script>a</script/>b</p>` holds the text `>b`),
and at its `>` outside one (`<script>a</script/>b`).
A by-product: the two places read the end tag apart, and neither expects a `/`.
A printer prints the end tag `</script>`, which would turn the text into the tag's end.
`decided by: 3, cost`
`fixture: astro/raw-text-end-tag.astro`
`runner: < or / in a raw end tag`

## Svelte

### How Svelte's AST holds a node

Ours: every node where it is written: a root `script` and `style` and `<svelte:options>` among the root's children,
a block's branches as its children, `{:else if}` one of them, a doctype as a doctype, `svelte:element`'s and `svelte:component`'s `this` among their attributes,
the source's trailing whitespace in its last text, and a tag's code with the parentheses and comments around it.
Svelte's compiler puts a root script, style and `<svelte:options>` apart (`instance`, `module`, `css`, `options`), holds each branch's content as a field of the block (`consequent`, `fallback`, `then`), nesting an `{:else if}` in the `{:else}` before it,
reads `<!doctype html>` as a void element named `!doctype` with an attribute `html`, takes `this` out of the attributes,
parses the source with its trailing whitespace trimmed, gives an empty `script` or `style` an empty text, and leaves an expression's parentheses and the comments around it out of its node.
`dialects.ts` puts each back where it was written.
`decided by: representation`
`fixture: svelte/attributes.svelte`, `fixture: svelte/blocks.svelte`, `fixture: svelte/elements.svelte`

### A number's type annotation read as a call in `{#each}`

Ours: `{#each xs as x: -1 (x)}` is the pattern `x: -1` and the key `x`, as rsvelte (another reader of Svelte) reads it:
a `(` after a type's number starts the key, as after a name.
Svelte's compiler reads the pattern `x: -1 (x)` and no key: its acorn-typescript reads the `-` literal type's operand as an expression
(`parseMaybeUnary`), taking `1 (x)` as a call, and `read_type_annotation` takes that end, an accident.
Printed as written, the output reads to the compiler as the input did.
`decided by: 4 (rsvelte's reading, where the compiler's is an accident of its TypeScript parser)`
`fixture: svelte/typescript.svelte`

### How a root style closes

Ours: a root `style` closes at its first `</style`, which whitespace and `>` must follow, whatever its language (`lang`),
as HTML's raw text and `prettier-plugin-svelte`'s cut (`snipTagContent`) end; with no such end, an error.
Svelte's compiler parses every root style as CSS, `lang` aside, and closes it at the first `</style` between its rules,
the whitespace and `>` after it optional (`read_style`'s `parser.read(/\s*>/y)`, whose result it does not check):
`<style>p::after { content: "</style>"; }</style>` is one style, `<style>a{}</style!>x` a style and the text `!>x`.
Reading its CSS would take a lexer for every language a `lang` names, which a build's preprocessor turns into CSS first
(SCSS's `//` comments: read as CSS, a quote in one runs a string past the style's end), and the compiler's own parse rejects that source;
reading the `>` as optional would make a printer add one the source lacks to what is likely a typo, and the AST hold an end tag with no `>`.
No real file seen holds either (684 root styles the compiler parses close where ours do).
`decided by: 3, cost`
`fixture: svelte/style-end-in-css.svelte`, `fixture: svelte/style-end-tag.svelte`, `fixture: svelte/style-lang.svelte`
`runner: root style closed at its first </style`

### An unclosed quote in a root script's or style's attribute

Ours: an error, as in every other attribute (Svelte's too): `<style lang="scss{>` reports the value unterminated.
Svelte's compiler reads a root `script`'s and `style`'s attributes statically (`read_static_attribute`), whose value pattern
(`"([^"]*)"|'([^'])*'|([^>\s]+)`) falls back to an unquoted one: `"scss{` up to the `>`, which it then reads as quoted, dropping its first and last character (`scss`).
A by-product of its pattern, on a value no build means; an elsewhere-unterminated quote is an error in its other readers.
No real file seen holds one.
`decided by: 3, cost`
`fixture: svelte/root-attribute-quote.svelte`
`runner: unclosed quote in a root attribute`

### A slot in a declarative shadow root

Ours: a `<slot>` is Svelte's slot everywhere, which an ancestor's end tag does not close:
`<template shadowrootmode="open"><slot></template>` is an error.
Svelte's compiler reads one inside an element with a `shadowrootmode` attribute as an HTML element (`parent_is_shadowroot_template`), which the `</template>` closes.
Reading so would take each `slot`'s ancestors at its start tag; a declarative shadow root in a component is rare, and none seen leaves its slot open
(one real file in 10,696 holds one, `<slot></slot>`).
`decided by: 3, cost`
`fixture: svelte/shadow-root-slot.svelte`
`runner: open slot in a shadow root`

### Elements named with an exclamation mark

Ours: what `<!` opens but a comment and a doctype, and `</!`, is a bogus comment up to its `>`, as in every other dialect and the HTML tokenizer
(`<!x>`, the `</!x>` closing it, `<![CDATA[a]]>`); `<!doctype` and anything after it a doctype (`<!doctypehtml>` too; DIVERGENCES.md#how-sveltes-ast-holds-a-node).
Svelte's compiler reads `<!` and letters as an element's name (`regex_doctype_name`): `<!x>a</!x>` is an element `!x` holding `a`,
closed by `</!x>` or an ancestor's end tag, `<!doctypehtml>` too (a doctype to the page); only `!doctype`, in any case, is void, and it reports `<![CDATA[` and a lone `</!x>`.
It means the name for a doctype; the others are its by-product, which it writes into the page as it read them (`<p><!x>a</p>` compiles to `<p><!x>a</!x></p>`, a doctype to `<!doctype html=""/>`):
the page's HTML parser reads them as bogus comments around the text, ours, and what renders of static content
(with a dynamic part, `<!x {a}>` or `<!x>{a}</!x>`, the compiled code addresses an element the page holds as a comment).
What it reports instead, and so writes nothing of (`<![CDATA[`, a lone `</!x>`, `<!x>` or `<!doctypehtml>` left open), reads as the other dialects read it.
Printed as written, the output reads to the compiler as the input did. `dialects.ts` reads its element as the page does,
but where the element holds what HTML's implicit closing reads otherwise (`<p><!x><dl>`: the page's `<dl>` closes the `p`, as ours does).
`decided by: 2 (a by-product it writes into the page, whose HTML parser is the norm there: AGENTS.md "The one rule"), 4 for what it reports (the HTML tokenizer's, the other dialects' reading)`
`fixture: svelte/bang-element.svelte`
`runner: element named !x`

## Kept: the oracles over the norm

Not divergences: places where the oracle reads against the norm and we keep its reading, recorded so that they are not reopened.
Svelte's readings are noted too.

### Raw text elements that hold markup

Ours: `xmp`, `iframe`, `noembed`, `noframes`, `noscript` and `plaintext` hold markup, as the oracles read them.
Browsers read their content as raw text (`noscript` only with scripting on).
None of them holds markup in valid HTML (obsolete, or nothing allowed) but `noscript`, whose markup is what a printer formats.
What browsers read as their text renders nothing, or (`xmp`, `plaintext`) prints as written.
Svelte and Astro read markup too.
HTML callers looking for scripts can opt into the browser's reading with `with_html_raw_text()`.
In `<xmp><script>foo</xmp><script>debugger;</script>`, the first `<script>` is text and only the second starts a script.
`decided by: 2 (intent: Angular's tag table)`
`fixture: html/raw-text.html`, `fixture: html-raw-text/elements.html`

### CDATA in HTML content

Ours: the section is kept whole, as `angular-html-parser` (and Angular's compiler) does.
Browsers read `<![CDATA[a>b]]>` outside SVG and MathML as a bogus comment up to the first `>`, then text:
the cut would leave the rest as text a printer re-spaces.
Vue reports it, and Svelte, whose page reads it as a bogus comment, which ours reads (DIVERGENCES.md#elements-named-with-an-exclamation-mark).
`decided by: 2 (intent: explicit CDATA lexing, in Angular's compiler too)`
`fixture: html/markup.html`

### Duplicate attributes

Ours: kept, as in the oracles (and Astro).
Browsers drop all but the first, which would drop source; printed as written, the output drops the same ones.
Vue and Svelte report them.
`decided by: representation`
`fixture: html/markup.html`

### Quotes in attribute names

Ours: an error, as in the oracles (in Vue, inside a plain attribute name; one opening a name, and any in a directive name, are part of it, as Vue reads them).
The HTML tokenizer reads `<a b"c>` as an attribute named `b"c`, with a parse error.
Such a name is almost always a template's expression nesting the quotes of a value (`content="{{ f("-") }}"`, in Nunjucks or Askama files):
read as browsers do, the printer would re-space what follows the cut value, changing the expression.
Angular's bracketed names may hold quotes (DIVERGENCES.md#bracketed-attribute-names).
Astro's compiler reads a quote as part of an attribute's name, one right after a tag's name too (`<p'/>` is `p` with an attribute `'`).
`decided by: 4 (the shared reading would let a printer alter a template's expression)`
`fixture: vue/compiler-readings.vue`

### Slash in a start tag

Ours: a `/` that no `>` follows is an error (`<a / b>`, `<C a="b"/ c>`), as in the oracles (Vue reports `Illegal '/' in tags.`).
Browsers ignore the `/`, with a parse error; reading it so would drop it from the output.
`decided by: 4 (the shared reading would drop the slash)`

### Raw text in foreign elements

Ours: in HTML and Angular, `script`, `style` and the other raw text elements hold raw text in SVG and MathML too, as the oracles read them
(Vue reads markup there, as we do).
Browsers read their content as markup there.
A printer formats it as the language the element names, which browsers read as the same text, or prints it as written.
`decided by: 2 (intent: Angular's tag table, which names no namespace)`
`fixture: html/raw-text.html`

### Void element end tags in HTML and Angular

Ours: `</br>` is an error, as in `angular-html-parser` and Angular's compiler.
Browsers read it as `<br>`, with a parse error, which is tree construction we do not do (AGENTS.md "Trees").
`decided by: 4 (reading it as a br element would print a tag that is not written)`

### Trees rebuilt on a parse error

Ours: the written nesting, as in the oracles (AGENTS.md "Trees");
an end tag that would close an element that cannot close implicitly is an error (the adoption agency's `<b><i>x</b>y</i>`).
Browsers rebuild it on a parse error: foster parenting, the adoption agency, nested `a`.

```html
x<table>t<tr><td>c</td></tr></table>
<!-- browsers: the text "xt", then the table; ours (the oracles): "x", then a table holding "t" -->
```

A printer working from the written nesting lays `t` out inside the table, as Prettier does;
the line breaks it adds there render as a space between `x` and `t` once a browser moves `t` out.
A template's source is no page a browser reads (`<table>{% for r in rows %}<tr>`), so the written nesting is formatted as is, best effort.
`decided by: Trees`
`fixture: html/implicit-close.html`
