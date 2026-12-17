// The dialects the differential compares: each one's oracle, our signature in its shape,
// and the shapes DIVERGENCES.md documents, shared by `run.ts` and `probe.ts`.
// Astro's is its compiler's `parse` (`@astrojs/compiler-rs`), whose errors fail the component.
// Svelte's is its compiler's `parse` (modern AST), whose errors fail the component.
// Angular's oracle is its compiler's `HtmlParser`, and its `parseTemplate` for the readings of `@for` and `@if`,
// of a microsyntax and of the blocks it connects to a primary one, whose errors fail the template; a block it reports reads as `UNKNOWN`, which matches any of ours.
import { parse as parseAstro } from "@astrojs/compiler-rs";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { HtmlParser, Lexer, ParseLocation, ParseSourceFile, ParseSourceSpan, Parser as ExpressionParser, parseTemplate } from "@angular/compiler";
import { parse as parseVue } from "@vue/compiler-dom";
import { parseHtml } from "angular-html-parser";
import { parse as parseSvelte } from "svelte/compiler";

const ROOT = path.resolve(import.meta.dirname, "../..");
const BIN = path.join(ROOT, "target/debug/sig-batch");

export type Sig = unknown[] | string;

/** The text of an oracle's `span` in `source`. */
const sliceOf = (source: string, span: any): string => source.slice(span.start.offset, span.end.offset);

/** Angular's template compiler, with the options it compiles a component's template with: the norm of `angular`. */
export const compileTemplate = (source: string) => parseTemplate(source, "template.html", { preserveWhitespaces: true });

/** A node kind the signature does not know: the harness, not the input, needs fixing. */
export class UnknownNode extends Error {}

const TEXT = ["a", "foo bar", " ", "  ", "\n", "\r\n", "\t", "é", "<", ">", "&amp;", "&", '"', "'", "=", "/", "{", "}"];

const HTML_TOKENS = [
  ...TEXT,
  "<div>", "<DIV>", "<span>", "<b>", "<A>", "</a>", "<my-el>",
  "<p>", "</p>", "<ul>", "<li>", "</li>", "<dl>", "<dt>", "<dd>",
  "<table>", "<tr>", "<td>", "</td>", "<th>", "<tbody>", "<thead>",
  "<select>", "<option>", "<optgroup>", "</option>",
  "<br>", "<br/>", "<br />", "<img src=x>", "<hr>", "</br>", "<input value='1'>",
  "<div a=1 b=\"x y\" c='z' d>", "<div\n  a\n>", "</ div >", "<p\tclass=\"c\">",
  "<pre>", "<pre>\n", "<pre>\r\n", "<textarea>\nx &amp; <b></textarea>", "<title>t</title>",
  "<script>a < b</script>", "<script>x</SCRIPT >", "<style>a>b{}</style>",
  "<svg>", "<svg><path d=\"M0\"/></svg>", "<svg><title><b>t</title></svg>", "<math>",
  "<!-- c -->", "<!x>", "<?x?>", "<![CDATA[x]]>", "<!doctype html>", "<!DOCTYPE html>",
  "<!--[if IE]><p>ie</p><![endif]-->", "<!--[if !IE]><!-->", "<!--<![endif]-->",
  "{{ a }}", "{{", "}}",
];

const VUE_TOKENS = [
  ...TEXT,
  "<div>", "<span>", "<p>", "<li>", "<C>", "</c>", "<Transition>", "</transition>",
  "<div/>", "<C />", "<br>", "<br/>", "<input>", "<Input>",
  "<div :a=\"b\" @click.stop=\"f\" v-if=\"x\">", "<C #default=\"{ i }\" #item.name v-slot:h>",
  "<C v-bind:[k].camel=\"v\" .p=\"v\" @[e]=\"h\" v-on:keyup.enter.prevent=\"g\">",
  "<div v-pre>", "<div v-pre:a>", "<div v-pre.m>", "<div a=b c>", "<div v-model.trim='m'>",
  "<C v-slot.m=\"p\">", "<C #.m=\"p\">", "<C v-slot:.m>", "<C #[a.b].c=\"p\">",
  "<li v-for=\"(x, i) in xs\">", "<li v-for='x of xs'>", "<li v-for=\" { a, b }, k , i  in\n o \">",
  "<li v-for=\"[a, b], k, i, j in xs\">", "<li v-for=\"(, i) in xs\">", "<li v-for=\"x inxs\">", "<li v-for=\" in xs\">",
  "<pre>", "<pre>\n", "<textarea>\n{{ t }}</textarea>", "<title>{{ t }} <b></title>",
  "<script>a < b</script>", "<style>a>b{}</style>", "<svg>", "<svg><style>a<b</style></svg>",
  "<Title><b>t</b></Title>", "<tItle><b>t</b></tItle>", "<tiTLE><b></tiTLE>",
  "<Textarea>{{ t }}<b></Textarea>", "<Style><b>a</b></Style>",
  "<!-- c -->", "{{ a }}", "{{ a<b }}", "{{ '}}' }}", "{{", "}}", "{{ <div> }}",
  "</ div>", "<!-- c --!>", "</br>", "<C :=\"o\" v-bind:=\"p\">", "<title><{{ t }}</title>",
];

const ASTRO_TOKENS = [
  ...TEXT,
  "---", "---\nconst a = '---'; // ---\n---\n",
  "<div>", "<span>", "<p>", "<li>", "<b>", "<C>", "<Card.Header>", "<my-el>", "<DIV>",
  "<div/>", "<C />", "<br>", "<br/>", "<br></br>", "<input>", "<input></input>", "<Input>",
  "<div a=1 b=\"x y\" c='z' d>", "<a href=/>", "<a b=c=d>", "<p is:raw>", "<C is:raw>", "<div\n  a\n>",
  "<pre>", "<pre>\n", "<textarea>", "<title>", "<noscript>", "<template>",
  "<script>a < b</script>", "<script>a</scriptx>", "<script/>", "<style>a>b{}</style>", "<style>a</STYLE>b</style>", "<SCRIPT>", "<Style>",
  "<svg>", "<svg><style>a<b</style></svg>", "<math>", "<math><mi>{x}</mi></math>",
  "<!-- c -->", "<!-- c --!> d -->", "<!-->a-->", "<!x>", "<?xml version=\"1.0\"?>", "<![CDATA[x]]>", "<!doctype html>", "<div></ div>",
  // Expressions: chunks, markup alone, what the lexer skips or tells apart, attributes
  "{a}", "{a ? <b/> : <c>x</c>}", "{<a/> && x}", "{ /* c */ <a/> && x}", "{xs.map(x => <li>{x}</li>)}", "{a && <p/> <q/>}",
  "{a && <p/><!-- c --><q/>}", "{a && <p>{b && <i/>}</p>}", "{a && <p>t</p>\n<q/>}", "{a && <br>}", "{(<p/>)}", "{[<p/>, <q/>]}",
  "{\"}\"}", "{'<p>'}", "{`${a}}`}", "{`<p>${a}</p>`}", "{/}/.test(a)}", "{a / b}", "{a < b}", "{a<b}", "{a++ < b}", "{a.in < b}",
  "{typeof <p/>}", "{a in <p/>}", "{a // }\n}", "{a /* } */}", "{/* c */}", "{}", "{ }", "{a ? <T,>(x: T) => x : b}",
  "{a && <日本>x</日本>}", "{a && <p>it's</p>}", "{a && <p>{\"}\"}</p>}", "{a && <style>{</style>}", "{a && <p is:raw>{</p>}",
  "<a b={c}>", "<a {c}>", "<a {...c}>", "<a {{a: 1}}>", "<a b={<p/> && x}>", "<a b={<p/> <q/>}>", "<a b=`x${y}`>", "<a b=`x${<p/>}`>",
  "<a b={`}`}>", "<a b={a > b}>", "<a b=\"{c}\">", "<a b={c}d>", "<a b = {c}>",
  // Fragments, start-tag comments, type arguments, JSX's `< p>`
  "<>", "</>", "<>x</>", "{a && <>x</>}", "{<>x</> y}", "{a && < >x</>}",
  "<a // c\n b>", "<a /* c */ b>", "<a b/* c */>", "<a /* c */>", "<a {/* c */}>", "<a // c>",
  "<C<T>>", "<C<T> a>", "<C <T>/>", "<C<{a: 1}>/>", "<C<(a: T) => U>/>", "<C<\"a>b\">/>", "<C<T // >\n>",
  "{a && < p/>}", "{< p>x</ p>}", "{a && </* c */p/>}", "{a && < !-- c -->}",
  // JS whitespace, names ending at `{`, what the lexer reads as one token
  "<a\u00a0b>", "<a b\u00a0c>", "<a b={c}\u3000d>", "{a &&\u00a0<p/>}", "{\u00a0<p/>\u00a0}", "<input{a}>", "<C{...a}/>", "<C /* c */ <T>/>",
  "{a // c\r}", "{a // c\u2028}", "{'a\\\r\nb'}", "{[...await /}/.exec(s)]}", "{1. / 2}", "{a && <C extends />}", "{<a/>{b}\n}",
  "{...a}", "<a b={<p {} />}>", "{/* c */ ...a}", "<a {/* c */ ...c}>", "{ // c\n...a}", "<p>{...a.map((x) => <b/>)}</p>",
  // What a `)` or a word tells the lexer: a statement's head, a name, `of`; a division after any `}`
  "{() => { if (a) /}/.test(b) }}", "{() => { while (a) /<p>/.exec(b) }}", "{() => { do a; while (b) /}/.test(c) }}",
  "{() => { for await (const x of y) /}/.test(x) }}", "{() => { if (a) <p/> }}", "{`${() => { if (a) /}/.test(b) }}`}",
  "{() => { for\u00a0(const x of /}/.exec(s)) x }}", "{a.if(b) / <C/>}", "{a?.for(b) / <C/>}", "{a. /* c */ while(b) / <C/>}",
  "{({ if(a) {} }) / <C/>}", "{x as { if(a): b } / <C/>}", "{class { #if(a) {} }}", "{#a in b}",
  "{of / <C/>}", "{of /x // }\n}", "{a.of / <C/>}", "{() => { for (of / <C/>;;) break }}",
  "{() => { for (var a = of / <C/>;;) break }}", "{() => { for (const of of xs) of }}",
  "{function() {} / <C/>}", "{class {} / <C/>}", "{async function() {} / <C/>}", "{@d class {} / <C/>}",
  "{function(): {a: 1} {} / <C/>}", "{x as () => {} / <C/>}", "{x as keyof {a: 1} / <C/>}", "{({ a() {} }) / <C/>}",
  "{() => { for (;{} / <C/>;) break }}", "{`${a}` / <C/>}", "{`${{a: `${b}`}}`}",
  // Names end at a character no JSX name holds: the rest is an attribute (`<Ns:Comp/>`), an end tag of one an error
  "<Ns:Comp a/>", "<a:b>", "</a:b>", "<a@b/>", "<scr!pt/>", "<a$b_c.d-e/>",
];

const ANGULAR_TOKENS = [
  ...TEXT,
  "<div>", "<span>", "<p>", "<ul>", "<li>", "<my-cmp>", "<my-cmp />", "<div />", "<br>", "<pre>", "<pre>\n",
  "<div [a]=\"b\" (c)=\"d()\" *ngIf=\"e\" #f>", "<!-- c -->",
  "{{ a }}", "{{ '}}' }}", "{{ a // b }}", "a@b.com",
  "@if (a) {", "@else if (b) {", "@else {", "@for (i of xs; track i) {", "@empty {", "&nbsp;", "&#32;", "<![CDATA[ ]]>", "<!--[if IE]><!-->", "@boundary {", "@error {",
  "@switch (a) {", "@case (1)", "@case (2) {", "@default {", "@defer (on idle) {", "@placeholder {",
  "@defer (on viewport({rootMargin: '10px'}); prefetch when a && b) {", "@defer (hydrate on hover, timer(500ms);on interaction(t),) {",
  "@defer (when x | async; prefetch on viewport(t), idle) {", "@defer (on idle, viewport({rootMargin: '1px'}); hydrate on timer(1.5s)) {",
  "</ div>", "<!-- c --!>", "<!-->", "<style>a</ style >", "<svg:g>", "<svg:rect/>", "<svg><title><b>t</b></title></svg>",
  "<div\u00a0a=b\u00a0c>", "{{ a",
  "@let a = b;", "@let x = '}';",
  "{n, plural, =0 {none} other {{{ n }} items}}", "{a, select, x {<b>X} y {<i>Y</i>}}", "{a, select, x {{b, plural, =1 {one}}}}",
  "{n, plural, =0 {", "} other {", "}}",
  "<div ngNonBindable>", "<p title=\"a {{ b }} {{ '}}' }}\">", "<p title='{{ a // \"c }}'>", "<p title=\"{{ 'a\\\"b' }}\">", "<p [a]=\"b?&quot;c&quot;:d | p\">", "{{ &apos;a//b&apos; }}", "<p (a)=\"f(&quot;;&quot;)\">", "<a href={{x}}>",
  "<p [a]=\"{{ b\" c=\"{{ <b> }}\">",
  "<li *ngFor=\"let x of xs | p: 1 : n; index as i trackBy f\">", "<p *ngIf=\"a ? b : c | async as d; else e\">",
  "<p *ngIf=\"f('; ,', [a, b]) && !c?.d in {e: `${ g }`}\">", "<p *x=\"a /b/ c\">",
  "<div a // c\n>", "<div /* c */ a>", "<div a=b/* c */>",
  // Expressions: root pipes, pipes not at the root, comments, a regular expression
  "{{ a | p: x : y | q }}", "{{ (a | p) }}", "{{ a ? b : c | p }}", "{{ a | p: b ? c : d }}", "{{ `${a | p}` }}",
  "{{ /a|b/.test(c) | p }}", "{{ a || b | p }}", "{{ a | p // c }}", "{{ a | }}", "{{ a | p q }}",
  "<p [a]=\"b | p: 1\">", "<p [a]=\"{b: c} | p\">", "<p [a]=\"a : b\">", "<p [a]=\"f(a | p)\">", "{{ [...a | p, ...(b | q)] }}", "{{ f(...(a | p), ...b | q) }}", "{{ {...a | p, k: b, ...(c | q)} }}",
  "{{ (a ? b : c) | p }}", "{{ ((a ? b : c)) | p: (x ? y : z) : w ? v : u }}", "{{ (a ? b : c).d | p }}", "{{ (a) ? (b) : c }}", "{{ (x => a ? b : c) | p }}", "{{ f | p: x => a ? b : c }}",
  "<p (a)=\"b(); c = d;\">", "<p (a)=\"b;; c ? d() : e // f\">", "<p (a)=\"b | c\">", "<p (a)=\"\">", "<p (a)=\"f(); // c\">", "{{ f(a,) }}", "<p (a)=\"f(a, b,)\">", "{{ [a,] }}", "{{ g({a: 1,}) }}", "<input [(a)]=\"b.c | d\">", "<input [(a)]=\"b // c\">", "<p bind-a=\"b | c: d\">", "<p on-a=\"b(); c\">", "<input bindon-a=\"b\">", "<p bind-=\"a\" on-=\"b\">", "<div ngNonBindable>", "<p ngNonBindable [a]=\"b\">@if (c) {<i [d]=\"e\">{{ f }}</i>} @let g = h; {{ i < j }}</p>",
  // Updates (`++`, `--`): an action's only, an error elsewhere; `- -a` two minuses; a name starting with `:`
  "<p (a)=\"--b; c = d++; f(e--)\">", "<p (a)=\"x = - -y\">", "<p [a]=\"b++\">", "{{ --a }}", "{{ a--b }}", "{{ - -a }}", "{{ `${a++}` }}", "<p *ngIf=\"a++ as b\">", "{{ f(x => a++) }}", "<p [a]=\"f(() => --b, c)\">", "@let a = b--;", "@if (a++) {",
  "<p :a=\"b\">", "<div :a>",
];

// ---
// Oracle signatures, the shape `tasks/sig/src/main.rs` documents.

function stripQuotes(value: string): string {
  return /^(["']).*\1$/s.test(value) ? value.slice(1, -1) : value;
}

const LEADING_LF = /^(\r\n|\n|\r)/;
const IGNORES_FIRST_LF = new Set(["pre", "textarea", "listing"]);
export const VOID = new Set("area,base,br,col,embed,hr,img,input,link,meta,param,source,track,wbr".split(","));
// Its attributes' quoted values may hold `<` and `>`
const VOID_TAG = `<(?:${[...VOID].join("|")})\\b(?:"[^"]*"|'[^']*'|[^<>"'])*(?<!/)>`;

/** The line break `pre` / `textarea` / `listing` drop: strip it from the first text. */
function leadingLf(children: unknown[][]): boolean {
  const first = children[0];
  if (first?.[0] !== "t") return false;
  const text = first[1] as string;
  const lf = LEADING_LF.exec(text);
  if (!lf) return false;
  const rest = text.slice(lf[0].length);
  if (rest === "") children.shift();
  else first[1] = rest;
  return true;
}

/**
 * An element's signature from an oracle's node: `name` as written, `ended` when an end tag closed it.
 * The oracles drop a text that was only the ignored line break; the start tag's end tells whether there was one.
 */
function elementSig(source: string, n: any, name: string, ended: boolean, attrs: unknown[], children: unknown[][]): unknown[] {
  // Not in an implicit namespace (`:svg:pre`)
  const lfTag = !/^:\w+:/.test(n.name) && !n.isSelfClosing && IGNORES_FIRST_LF.has(name.toLowerCase());
  const lf = lfTag && (leadingLf(children) || LEADING_LF.test(source.slice(n.startSourceSpan.end.offset)));
  let flags = n.isSelfClosing ? "/" : "";
  if (ended && !n.isSelfClosing) flags += "e";
  if (lf) flags += "lf";
  return ["el", name, flags, attrs, children];
}

/** `angular-html-parser`, with the options Prettier passes for `html`. */
function angularHtmlParserSig(source: string): Sig {
  const { rootNodes, errors } = parseHtml(source, { canSelfClose: true, allowHtmComponentClosingTags: true });
  if (errors.length > 0) return `error: ${errors[0].msg}`;
  const slice = (span: any) => sliceOf(source, span);
  const nodes = (nodes: any[]): unknown[][] => nodes.map(node);
  function node(n: any): unknown[] {
    switch (n.kind) {
      case "element": {
        const attrs = n.attrs.map((a: any) => [slice(a.keySpan), a.valueSpan ? stripQuotes(slice(a.valueSpan)) : null]);
        return elementSig(source, n, slice(n.nameSpan), n.endSourceSpan !== null, attrs, nodes(n.children));
      }
      case "text":
        return ["t", slice(n.sourceSpan)];
      case "comment": {
        const raw = slice(n.sourceSpan);
        return ["c", raw.startsWith("<!--") ? raw.slice(4, -3) : raw.slice(raw.startsWith("<!") ? 2 : 1, -1)];
      }
      case "docType":
        return ["d", slice(n.sourceSpan)];
      case "cdata":
        return ["x", slice(n.sourceSpan)];
      default:
        throw new UnknownNode(`unexpected node ${n.kind}`);
    }
  }
  return mapNodes(nodes(rootNodes), mergeTexts);
}

const angularParser = new HtmlParser();
/** `@angular/compiler`'s token types for an interpolation in a text and in an attribute value. */
const INTERPOLATION = 8;
const ATTR_VALUE_INTERPOLATION = 18;

/** `@angular/compiler`'s tree, parsed with the options its template compiler passes. */
function angularCompilerSig(source: string): Sig {
  const { rootNodes, errors } = angularParser.parse(source, "template.html", {
    tokenizeExpansionForms: true,
    tokenizeBlocks: true,
    tokenizeLet: true,
  });
  if (errors.length > 0) return `error: ${errors[0].msg}`;
  // Its template compiler reports a microsyntax error as the template's
  let bindingError: string | null = null;
  // Compiled only for a template with a block to compare
  let compiled: ReturnType<typeof blockReadings> | undefined;
  const slice = (span: any) => sliceOf(source, span);
  // Under `ngNonBindable` (`nonBindable`) as its template compiler reads it (`NonBindableVisitor`):
  // a block's markers, `@let` and `{{ }}` are text, an attribute is a plain one
  const asText = (n: any): unknown[][] | null => {
    switch (n.constructor.name) {
      case "Text":
      case "LetDeclaration":
        return [["t", slice(n.sourceSpan)]];
      case "Block":
        return [["t", slice(n.startSourceSpan)], ...nodes(n.children, true), ...(n.endSourceSpan ? [["t", slice(n.endSourceSpan)]] : [])];
      default:
        return null;
    }
  };
  const nodes = (nodes: any[], nonBindable = false): unknown[][] =>
    nodes.flatMap((n) => (nonBindable && asText(n)) || (n.constructor.name === "Text" ? node(n, nonBindable) : [node(n, nonBindable)])) as unknown[][];
  function node(n: any, nonBindable: boolean): any {
    switch (n.constructor.name) {
      case "Element": {
        // As written: Angular's name carries the namespace (`:svg:rect`)
        const name = /^<([^\t-\x20\xa0>\/<'"=]+)/.exec(slice(n.startSourceSpan))![1];
        // A void or self-closed element ends at its start tag
        const end = n.endSourceSpan;
        const ended = end !== null && end.start.offset !== n.startSourceSpan.start.offset;
        // A value's span leaves its quotes out
        // Start-tag comments go among the attributes, in source order; ours leaves out a `//` one's trailing whitespace
        const attrs = [
          ...n.attrs.map((a: any) => {
            const attr: unknown[] = [slice(a.keySpan), a.valueSpan ? slice(a.valueSpan) : null];
            if (nonBindable) return [a.sourceSpan.start.offset, attr];
            // Its compiler binds the `{{ }}` in a name it reads as no binding of another kind (`parseAttribute`)
            const interpolations = (a.valueTokens ?? []).filter((t: any) => t.type === ATTR_VALUE_INTERPOLATION && t.parts.length === 3).map((t: any) => t.parts[1]);
            if (interpolations.length > 0 && !BOUND_NAME.test(attr[0] as string)) {
              attr.push(interpolations, interpolations.map((e: string) => expressionReading(decodeReferences(e))));
            }
            if (PROPERTY_NAME.test(attr[0] as string) && a.valueSpan) {
              attr.push(["ex", expressionReading(decodeReferences(attr[1] as string))]);
            }
            if (EVENT_NAME.test(attr[0] as string) && a.valueSpan) {
              attr.push(["ac", actionReading(decodeReferences(attr[1] as string))]);
            }
            if (attr[0].startsWith("*") && a.valueSpan) {
              const bindings = templateBindings(attr[0].slice(1), decodeReferences(attr[1] as string));
              if (typeof bindings === "string") bindingError ??= bindings;
              attr.push(["tb", bindings]);
            }
            return [a.sourceSpan.start.offset, attr];
          }),
          ...n.comments.map((c: any) => [c.sourceSpan.start.offset, ["comment", slice(c.sourceSpan).replace(/[ \t\n\f\r]+$/, "")]]),
        ]
          .sort((a, b) => a[0] - b[0])
          .map((a) => a[1]);
        const childrenNonBindable = nonBindable || n.attrs.some((a: any) => a.name === "ngNonBindable");
        return elementSig(source, n, name, ended, attrs, nodes(n.children, childrenNonBindable));
      }
      // Its interpolations are tokens; one without its `}}` is text to us
      case "Text":
        return n.tokens
          .map((t: any) => {
            if (t.type !== INTERPOLATION || t.parts.length !== 3) return ["t", slice(t.sourceSpan)];
            const decoded = decodeReferences(t.parts[1]);
            return ["i", slice(t.sourceSpan), quotes(decoded) > quotes(t.parts[1]), expressionReading(decoded)];
          })
          .filter((t: any) => t[1] !== "");
      // Trimmed, as Angular keeps it
      case "Comment":
        return ["c", n.value ?? ""];
      // Our parameters are trimmed (`AngularBlock::parameters`).
      case "Block": {
        // Its template compiler drops a `@for` or `@if` whose parameters it reports: no reading to compare
        const read = ["for", "if", "else if", "switch", "case", "defer"].includes(n.name);
        const at = n.startSourceSpan.start.offset;
        const connectable = CONNECTED_NAMES.has(n.name);
        if (read || connectable) compiled ??= blockReadings(source);
        const reading = read ? (compiled!.readings.get(at) ?? UNKNOWN) : NO_READING;
        // Connected (`AngularBlock::connected`): one of a primary's blocks in its tree;
        // past an error it reports, a block it drops (a stray `@else`, one in an unknown block) tells nothing
        let connected: unknown = false;
        if (connectable) {
          if (compiled!.connected.has(at)) connected = true;
          else if (compiled!.errors.some((error) => error <= at)) connected = UNKNOWN;
        }
        return ["b", n.name, n.parameters.map((p: any) => p.expression.replace(/^[ \t\n\f\r]+|[ \t\n\f\r]+$/g, "")), nodes(n.children), reading, connected];
      }
      // Our value is trimmed (`AngularLetDeclaration::value`).
      case "LetDeclaration": {
        const value = n.value.replace(/[ \t\n\f\r]+$/, "");
        return ["l", n.name, value, expressionReading(value.replace(/^[ \t\n\f\r]+/, ""))];
      }
      // Ours are trimmed (`AngularIcu`, `AngularIcuCase`); Angular's lexer skips the whitespace at the start of a case.
      case "Expansion":
        return ["icu", n.switchValue.trim(), n.type.trim(), n.cases.map((c: any) => ["case", c.value, nodes(c.expression, nonBindable)])];
      default:
        throw new UnknownNode(`unexpected node ${n.constructor.name}`);
    }
  }
  const sig = mapNodes(nodes(rootNodes), mergeTexts);
  return bindingError === null ? sig : `error: ${bindingError}`;
}

/** The names Angular's `parseAttribute` reads as a binding other than an interpolation. */
const BOUND_NAME = /^(?:\*|i18n(?:-|$)|bind-|let-|ref-|#|on-|bindon-|@|\[\(.+\)\]$|\[.+\]$|\(.+\)$)/;
/** What an oracle could not tell: it matches any reading of ours (`withUnknownAsOurs`). */
export const UNKNOWN = "?";
const NO_READING = [null, null, null, [], null, [null, null], []];

/** `oracle` with each `UNKNOWN` in it replaced by what `ours` holds there. */
export function withUnknownAsOurs(ours: unknown, oracle: unknown): unknown {
  if (oracle === UNKNOWN) return ours;
  if (!Array.isArray(oracle) || !Array.isArray(ours)) return oracle;
  return oracle.map((value, i) => withUnknownAsOurs(ours[i], value));
}

/** The names of the blocks Angular connects to a primary one (`isConnectedIfLoopBlock`, …). */
const CONNECTED_NAMES = new Set(["else if", "else", "empty", "placeholder", "loading", "error"]);
/** The nodes of Angular's template compiler that are a primary block's connected ones (an `IfBlock`'s branches past the first aside). */
const CONNECTED_NODES = new Set(["ForLoopBlockEmpty", "DeferredBlockPlaceholder", "DeferredBlockLoading", "DeferredBlockError", "BoundaryErrorBlock"]);

/** The `@for` and `@if` readings of Angular's template compiler (`parseTemplate`), by the block's start: `tasks/sig`'s `reading`;
 * the starts of the blocks it connects to a primary one, and of the errors it reports. */
// A block whose start holds an error it reports reads as `UNKNOWN`
function blockReadings(source: string): { readings: Map<number, unknown>; connected: Set<number>; errors: number[] } {
  const readings = new Map<number, unknown>();
  const connected = new Set<number>();
  let parsed: any;
  try {
    parsed = compileTemplate(source);
  } catch {
    return { readings, connected, errors: [0] };
  }
  const errors: number[] = (parsed.errors ?? []).map((e: any) => e.span.start.offset);
  const set = (n: any, reading: unknown[]) => {
    const { start, end } = n.startSourceSpan;
    const reported = errors.some((at) => start.offset <= at && at < end.offset);
    readings.set(start.offset, reported ? UNKNOWN : reading);
  };
  const slice = (span: any) => sliceOf(source, span);
  const walk = (nodes: any[]) => {
    for (const n of nodes) {
      if (CONNECTED_NODES.has(n.constructor.name)) connected.add(n.startSourceSpan.start.offset);
      if (n.constructor.name === "IfBlock") for (const branch of n.branches.slice(1)) connected.add(branch.startSourceSpan.start.offset);
      // An expression's reading, from the source the compiler parsed (`null` for none)
      const read = (e: any) => (e === null || e === undefined ? null : typeof e.source === "string" ? expressionReading(e.source.trim()) : UNKNOWN);
      if (n.constructor.name === "ForLoopBlock") {
        const lets = n.contextVariables.filter((v: any) => v.keySpan.start.offset !== v.keySpan.end.offset).map((v: any) => [slice(v.keySpan), slice(v.valueSpan)]);
        set(n, [n.item.name, n.expression.source.trim(), n.trackBy.source.trim(), lets, null, [read(n.expression), read(n.trackBy)], []]);
      } else if (n.constructor.name === "IfBlockBranch") {
        set(n, [null, null, null, [], n.expressionAlias?.name ?? null, [read(n.expression), null], []]);
      } else if (n.constructor.name === "SwitchBlock" || n.constructor.name === "SwitchBlockCase") {
        set(n, [null, null, null, [], null, [read(n.expression), null], []]);
      } else if (n.constructor.name === "DeferredBlock") {
        // `[prefix, name, reading, argument]` in source order, `reading` a `when`'s expression's or `viewport`'s options',
        // `argument` a `timer`'s delay or a trigger's reference (one in `viewport`'s options is in their reading);
        // `hydrate never` is no trigger we split
        const triggers: [number, unknown][] = [];
        for (const [prefix, all] of [["", n.triggers], ["prefetch", n.prefetchTriggers], ["hydrate", n.hydrateTriggers]]) {
          for (const [name, t] of Object.entries<any>(all)) {
            if (name === "never") continue;
            const at = (t.nameSpan ?? t.whenOrOnSourceSpan).start.offset;
            const argument = t.options ? UNKNOWN : (t.delay ?? t.reference ?? null);
            triggers.push([at, [prefix, name, name === "when" ? read(t.value) : viewportOptions(source, t), argument]]);
          }
        }
        triggers.sort((a, b) => a[0] - b[0]);
        set(n, [null, null, null, [], null, [null, null], triggers.map(([, t]) => t)]);
      }
      for (const value of Object.values(n)) {
        if (Array.isArray(value)) walk(value.filter((x) => x?.sourceSpan !== undefined));
        else if (value?.constructor?.name?.endsWith("Block") || CONNECTED_NODES.has(value?.constructor?.name)) walk([value]);
      }
    }
  };
  walk(parsed.nodes);
  return { readings, connected, errors };
}

/** The reading of a `viewport` trigger's options, `null` for none.
 * Their span is off past the first trigger of an `on` (the trigger's start counts twice), not their length:
 * they start at the `{` after the trigger's `(`. */
function viewportOptions(source: string, t: any): unknown {
  if (!t.options) return null;
  const open = source.indexOf("(", t.nameSpan.end.offset) + 1;
  const start = open + source.slice(open).search(/\S/);
  return expressionReading(source.slice(start, start + t.options.sourceSpan.end - t.options.sourceSpan.start));
}

const expressionParser = new ExpressionParser(new Lexer());
/** The directive's own key is placed before the value, so that its spans tell it apart. */
const KEY_OFFSET = -1e6;

/** A property binding's name (`[x]`, `bind-x`) or a two-way one's (`[(x)]`, `bindon-x`), both binding an expression,
 * as `parseAttribute` reads it: the delimiters by the prefix alone, so `[(a)-]` binds nothing. */
const PROPERTY_NAME = /^(?:bind(?:on)?-.+|\[\(.+\)\]|\[(?!\().+\])$/;

/** An event binding's name (`(x)`, `on-x`), as `parseAttribute` reads it. */
const EVENT_NAME = /^(?:on-.+|\(.+\))$/;

/** An action (an event binding's value) as Angular's compiler reads it, in `tasks/sig`'s shape (`["ac", …]`):
 * `[[statement, …], comment]`, each statement `[text, nested]`; `null` for an empty one, `UNKNOWN` where it reports an error. */
function actionReading(code: string): unknown {
  const location = new ParseLocation(new ParseSourceFile(code, "t.html"), 0, 0, 0);
  const { ast, errors } = expressionParser.parseAction(code, new ParseSourceSpan(location, location), 0);
  if (errors.length > 0) return UNKNOWN;
  const comment = (expressionParser as any)._commentStart(code);
  const commentText = comment === null ? null : code.slice(comment).replace(/[\x00-\x20\xa0]+$/, "");
  if (ast.constructor.name === "EmptyExpr") return commentText === null ? null : [[], commentText];
  const statements = ast.constructor.name === "Chain" ? ast.expressions : [ast];
  return [statements.map((n: any) => pieceOf(code, n)), commentText];
}

/** A piece of code: its text and its nested pipes. */
function pieceOf(code: string, n: any): unknown[] {
  const nested: unknown[] = [];
  collectNested(code, n, false, nested);
  return [code.slice(n.span.start, n.span.end), nested];
}

/** Where Angular reads an expression with pipes of its own below a piece's root (`parsePipe`):
 * the arguments of a call, an index, an array's elements, and parens; objects are handled in `collectNested`. */
const ELEMENTS: Record<string, string[]> = {
  Call: ["args"],
  SafeCall: ["args"],
  KeyedRead: ["key"],
  SafeKeyedRead: ["key"],
  LiteralArray: ["expressions"],
  ParenthesizedExpression: ["expression"],
};

/** The outermost pipes below `n` taking an element's place, in `tasks/sig`'s shape (`[text, in_parens, expression]`);
 * one in a conditional's branch is no element, and a template literal's are not read.
 * `inValue`: `n` is an object's value or a spread's expression, whose parens stay. */
function collectNested(code: string, n: any, element: boolean, out: unknown[], inValue = false): void {
  if (n === null || typeof n !== "object") return;
  if (Array.isArray(n)) {
    n.forEach((child) => collectNested(code, child, element, out));
    return;
  }
  if (!("span" in n)) return;
  const kind = n.constructor.name;
  if (kind === "TemplateLiteral") return;
  if (kind === "ParenthesizedExpression" && n.expression.constructor.name === "BindingPipe") {
    // Parens all of an element are no part of it: Angular reads the pipe there without them too (but an object's value's)
    const pipe = n.expression;
    out.push(
      element && !inValue
        ? [code.slice(pipe.span.start, pipe.span.end), false, nestedReading(code, pipe)]
        : [code.slice(n.span.start, n.span.end), true, nestedReading(code, pipe)],
    );
    return;
  }
  // A spread's expression is the element, whose parens stay, as an object's value's
  if (kind === "SpreadElement" && element) return collectNested(code, n.expression, true, out, true);
  // An object's values, a spread's among them (`{...a}`, a key of kind `spread`)
  if (kind === "LiteralMap") {
    n.values.forEach((value: any) => collectNested(code, value, true, out, true));
    return;
  }
  if (kind === "BindingPipe" && element) {
    out.push([code.slice(n.span.start, n.span.end), false, nestedReading(code, n)]);
    return;
  }
  const elements = ELEMENTS[kind] ?? [];
  for (const [key, child] of Object.entries(n)) {
    if (key === "span" || key === "sourceSpan" || key === "nameSpan" || key === "argumentSpan") continue;
    // A unary's operand is also its `right` (`-a` is a `0 - a` binary): read it once, as `expr`
    if (kind === "Unary" && (key === "left" || key === "right")) continue;
    collectNested(code, child, elements.includes(key) && kind !== "ParenthesizedExpression", out);
  }
}

/** A nested pipe's expression, in `expressionReading`'s shape (no comment). */
function nestedReading(code: string, n: any): unknown[] {
  const [root, pipes] = pipesOf(code, n);
  return [pieceOf(code, root), pipes, null];
}

/** The code below the pipes at `n`, and the pipes, first one first. */
function pipesOf(code: string, n: any): [any, unknown[]] {
  const pipes: unknown[] = [];
  let root = n;
  while (root.constructor.name === "BindingPipe") {
    pipes.unshift([root.name, root.args.map((a: any) => pieceOf(code, a))]);
    root = root.exp;
  }
  return [root, pipes];
}

/** An expression (`{{ }}`'s, a property binding's) as Angular's compiler reads it, in `tasks/sig`'s shape (`expression`);
 * `null` for an empty one, `UNKNOWN` where it reports an error: ours only those a TS printer would make read otherwise (`None`, the formatter keeps it as written). */
function expressionReading(code: string): unknown {
  const location = new ParseLocation(new ParseSourceFile(code, "t.html"), 0, 0, 0);
  const { ast, errors } = expressionParser.parseBinding(code, new ParseSourceSpan(location, location), 0);
  if (errors.length > 0) return UNKNOWN;
  if (ast.constructor.name === "EmptyExpr") return null;
  const piece = (n: any) => pieceOf(code, n);
  const [root, pipes] = pipesOf(code, ast);
  const comment = (expressionParser as any)._commentStart(code);
  return [piece(root), pipes, comment === null ? null : code.slice(comment).replace(/[\x00-\x20\xa0]+$/, "")];
}

/** A `*x` value's microsyntax as Angular's compiler reads it, in `tasks/sig`'s shape; the error it reports. */
function templateBindings(key: string, value: string): unknown[] | string {
  const location = new ParseLocation(new ParseSourceFile(value, "t.html"), 0, 0, 0);
  const { templateBindings, errors } = expressionParser.parseTemplateBindings(key, value, new ParseSourceSpan(location, location), KEY_OFFSET, 0);
  if (errors.length > 0) return errors[0].msg;
  // A key's span is its start and the length of its name, joined without whitespace and quotes (`expectTemplateBindingKey`):
  // the source it is read from runs over the same tokens, by Angular's lexer (DIVERGENCES.md "How Angular's AST holds a node")
  const tokens = new Lexer().tokenize(value);
  const text = (k: any) => {
    if (k === null || k.span.start < 0) return null;
    let at = tokens.findIndex((t: any) => t.index === k.span.start);
    if (at < 0) return value.slice(k.span.start, k.span.end);
    while (tokens[at + 1]?.isOperator("-") && tokens[at + 2]) at += 2;
    return value.slice(k.span.start, tokens[at].end);
  };
  return templateBindings.map((b: any) => {
    if (b.constructor.name === "ExpressionBinding") {
      const source = b.value === null ? null : b.value.source;
      return ["e", text(b.key), source, source === null ? null : expressionReading(source)];
    }
    const start = b.sourceSpan.start;
    return start >= 0 && /^let(?![\w$])/.test(value.slice(start)) ? ["l", text(b.key), text(b.value)] : ["a", text(b.value), text(b.key)];
  });
}

/**
 * angular-html-parser splits escapable raw text at entities, and keeps `{{ }}` inside its text;
 * a run of texts (and, with `interpolations`, interpolations) is one text.
 */
function mergeTexts(nodes: unknown[][], interpolations = false): unknown[][] {
  const out: unknown[][] = [];
  for (const n of nodes) {
    const last = out.at(-1);
    const text = n[0] === "t" || (interpolations && n[0] === "i");
    if (text && last?.[0] === "t") last[1] = (last[1] as string) + (n[1] as string);
    else out.push(text ? ["t", n[1]] : n);
  }
  return out;
}


/** The outermost JSX elements and fragments in `n`'s JS, in source order. */
function markupIn(n: any): any[] {
  const found: any[] = [];
  const walk = (v: any) => {
    if (!v || typeof v !== "object") return;
    if (Array.isArray(v)) return v.forEach(walk);
    if (v !== n && (v.type === "JSXElement" || v.type === "JSXFragment")) return found.push(v);
    for (const k in v) walk(v[k]);
  };
  walk(n);
  return found.sort((a, b) => a.start - b.start);
}

/** The fragment the compiler wraps an expression's sibling chunks in: its opening is zero-width. */
const isSynthetic = (m: any) => m.type === "JSXFragment" && m.openingFragment.start === m.openingFragment.end;

/** Astro's compiler, its frontmatter first (and the text before its fence, which it ignores). */

function astroOracle(source: string): Sig {
  const { ast, diagnostics } = parseAstro(source);
  const error = diagnostics.find((d: any) => d.severity === "error");
  if (error) return `error: ${error.text}`;
  const slice = (n: any) => source.slice(n.start, n.end);
  // The namespace, which a dropped line break after `pre`'s start tag is HTML's in;
  // without the empty text it holds a script that is no `AstroScript` in (`<script type="application/json" set:html={a}></script>`)
  const nodes = (list: any[], ns = "html"): unknown[][] =>
    list.filter((n) => !(n.type === "JSXText" && n.start === n.end)).map((n) => node(n, ns));
  function node(n: any, ns: string): unknown[] {
    switch (n.type) {
      case "JSXElement": {
        const o = n.openingElement;
        const name = slice(o.name);
        const own = name === "svg" ? "svg" : name === "math" ? "math" : ns;
        const inner = own === "svg" && name === "foreignObject" ? "html" : own;
        const attr = (a: any) =>
          a.type === "JSXSpreadAttribute"
            ? [null, expression(a, ns)]
            : a.value?.type === "JSXExpressionContainer"
              ? // A shorthand: its name is its source (`{a}`, `{{a: 1}}`), the attribute the expression
                source[a.start] === "{"
                ? [null, expression(a.value, ns, a.start, a.end)]
                : [slice(a.name), expression(a.value, ns)]
              : [slice(a.name), a.value === null ? null : stripQuotes(slice(a.value))];
        // Its start-tag comments, among the attributes as written; not those of an attribute's expression without JS it drops (`{/* c */}`)
        const inBraces = (c: any) =>
          source.slice(o.name.end, c.start).replace(JS_COMMENTS, "").trimEnd().endsWith("{");
        const comments = ast.comments.filter(
          (c: any) =>
            (o.typeArguments ?? o.name).end <= c.start &&
            c.end <= o.end &&
            !o.attributes.some((a: any) => a.start <= c.start && c.end <= a.end) &&
            !inBraces(c),
        );
        const attrs = [
          ...o.attributes.map((a: any) => [a.start, attr(a)]),
          ...comments.map((c: any) => [c.start, ["comment", slice(c).replace(/[ \t\n\f\r]+$/, "")]]),
        ]
          .sort((a, b) => a[0] - b[0])
          .map((a) => a[1]);
        // A script's content is one node spanning the element
        const script = n.children[0]?.type === "AstroScript";
        const content = script && n.closingElement ? source.slice(o.end, n.closingElement.start) : "";
        const children = script ? (content ? [["t", content]] : []) : nodes(n.children, inner);
        // It reads a void element as self-closing, `/>` written or not; a start-tag comment may end in `/` (`<a /* c */>`)
        const selfClosing = o.selfClosing && slice(o).endsWith("/>");
        const lf = own === "html" && IGNORES_FIRST_LF.has(name) && !selfClosing && leadingLf(children);
        let flags = selfClosing ? "/" : "";
        if (n.closingElement) flags += "e";
        if (lf) flags += "lf";
        // Ours the name through its type arguments (`C<T>`)
        const written = o.typeArguments ? source.slice(o.name.start, o.typeArguments.end) : name;
        return ["el", written, flags, attrs, children];
      }
      case "JSXText":
        return ["t", slice(n)];
      case "AstroComment":
        return ["c", slice(n).slice(4, -3)];
      case "AstroDoctype":
        return ["d", slice(n)];
      case "JSXExpressionContainer":
      case "JSXSpreadChild":
        return expression(n, ns);
      // Ours an element without a name
      case "JSXFragment":
        return ["el", "", "e", [], nodes(n.children, ns)];
      default:
        throw new UnknownNode(`unexpected node ${n.type}`);
    }
  }
  // An expression it reads to the end of the file without its `}`, reporting nothing
  let unterminated = false;
  /**
   * `["{", code, chunks]` of an expression container (or a spread attribute), each chunk a `\0` in `code`:
   * its outermost markup, siblings it wraps in a fragment of its own (zero-width opening, its children's span) unwrapped.
   */
  function expression(container: any, ns: string, start = container.start, end = container.end): unknown[] {
    const braced = source[start] === "{";
    if (braced && source[end - 1] !== "}") unterminated = true;
    const [from, to] = braced ? [start + 1, end - 1] : [start, end];
    const found = markupIn(container);
    let code = "";
    let at = from;
    const chunks = found.map((m) => {
      const synthetic = isSynthetic(m);
      const [chunkStart, chunkEnd] = synthetic ? [m.children[0].start, m.children.at(-1).end] : [m.start, m.end];
      code += source.slice(at, chunkStart) + "\0";
      at = chunkEnd;
      return synthetic ? nodes(m.children, ns) : [node(m, ns)];
    });
    return ["{", code + source.slice(at, to), chunks];
  }
  const head: unknown[][] = [];
  // Where the body starts: past the frontmatter and a line break after it, which it skips and ours keeps as text
  let start = 0;
  if (ast.frontmatter?.end > 0) {
    const open = source.indexOf("---");
    if (open > 0) head.push(["t", source.slice(0, open)]);
    head.push(["fm", source.slice(open + 3, ast.frontmatter.end - 3)]);
    const lf = /^\r?\n/.exec(source.slice(ast.frontmatter.end))?.[0] ?? "";
    if (lf) head.push(["t", lf]);
    start = ast.frontmatter.end + lf.length;
  }
  // It drops source silently: the rest of the component after a stray end tag (`</p>`), an unterminated comment
  // (through its first `>` and the text after it, or to the end): no reading of it, as its norm's output lacks it too.
  // The drops it reads so again are quirks: a void element's end tag, the text after a `<script/>`.
  const quirk = (gap: string, prev: any) =>
    VOID_END_TAGS.test(gap) ||
    (prev?.type === "JSXElement" && slice(prev.openingElement.name) === "script" && slice(prev).endsWith("/>") && !gap.includes("<"));
  function dropped(list: any[], from: number, to: number): string | undefined {
    let at = from;
    let prev;
    for (const n of [...list, { start: to, end: to }]) {
      const gap = source.slice(at, n.start);
      if (gap && !quirk(gap, prev)) return gap;
      // An end tag it makes up for an unterminated `is:raw` (`<C is:raw>a`)
      if (n.closingElement && !slice(n.closingElement).startsWith("</")) return slice(n);
      const inner =
        n.type === "JSXFragment"
          ? [n.openingFragment.end, n.closingFragment.start]
          : n.type === "JSXElement" && n.closingElement && n.children[0]?.type !== "AstroScript"
            ? [n.openingElement.end, n.closingElement.start]
            : undefined;
      const gapInside = inner && dropped(n.children, inner[0], inner[1]);
      if (gapInside) return gapInside;
      // An expression's markup: its elements' content, and all up to the `}` of markup alone (`{<a/> b}`)
      for (const m of n.type === "JSXExpressionContainer" || n.type === "JSXSpreadChild" ? markupIn(n) : []) {
        const synthetic = isSynthetic(m);
        const list = synthetic ? m.children : [m];
        // ... but whitespace before the `}`, which is code
        const end = list.at(-1)?.end;
        const to = m === n.expression && synthetic && source.slice(end, n.end - 1).trim() ? n.end - 1 : end;
        const gapIn = list.length > 0 && dropped(list, list[0].start, to);
        if (gapIn) return gapIn;
      }
      at = n.end;
      prev = n;
    }
  }
  const gap = dropped(ast.body, start, source.length);
  if (gap) return `error: the compiler drops ${JSON.stringify(gap.slice(0, 20))}`;
  const sig = mapNodes([...head, ...nodes(ast.body)], mergeTexts);
  return unterminated ? "error: an expression without its }" : sig;
}

/**
 * Ours in the shape of Astro's AST: it reads a bogus comment `<!` opens and CDATA as doctypes,
 * and drops an attribute's expression without JS (`<a {}>`, `<a {/* c *\/}>`).
 */
function astroShape(nodes: any[]): any[] {
  const empty = ([name, value]: any[]) =>
    name === null && value[0] === "{" && value[1].replace(JS_COMMENTS, "").trim() === "";
  return nodes.map((n) => {
    switch (n[0]) {
      case "bc":
        return n[2] === "<!" ? ["d", `<!${n[1]}>`] : n;
      case "x":
        return ["d", n[1]];
      case "el":
        return [n[0], n[1], n[2], n[3].filter((a: any[]) => !empty(a)), n[4]];
      default:
        return n;
    }
  });
}

function vueOracle(source: string): Sig {
  const errors: any[] = [];
  const ast = parseVue(source, {
    parseMode: "sfc",
    comments: true,
    whitespace: "preserve",
    onError: (e: any) => errors.push(e),
  });
  if (errors.length > 0) return `error: ${errors[0].message}`;
  const nodes = (nodes: any[]): unknown[][] => nodes.map(node);
  function value(p: any, nameLength: number): string | null {
    const rest = p.loc.source.slice(nameLength);
    const eq = /^\s*=\s*/.exec(rest);
    return eq ? stripQuotes(rest.slice(eq[0].length)) : null;
  }
  function node(n: any): unknown[] {
    switch (n.type) {
      case 1: {
        const children = nodes(n.children);
        const lf = n.ns === 0 && (n.tag === "pre" || n.tag === "textarea") && leadingLf(children);
        let flags = n.isSelfClosing ? "/" : "";
        if (!n.isSelfClosing && !VOID.has(n.tag)) flags += "e";
        if (lf) flags += "lf";
        const attrs = n.props.map((p: any) => {
          // `v-pre` itself stays a directive in Vue; we keep everything under `v-pre` plain.
          if (p.type === 6 || p.name === "pre") {
            const name = p.type === 6 ? p.nameLoc.source : p.rawName;
            return [name, value(p, name.length)];
          }
          const arg = p.arg ? p.arg.loc.source : null;
          const modifiers = p.modifiers.map((m: any) => m.content);
          const f = p.forParseResult;
          const vFor = f ? [f.value?.content ?? null, f.key?.content ?? null, f.index?.content ?? null, f.source.content] : null;
          return [p.rawName, value(p, p.rawName.length), p.name, arg, p.arg ? !p.arg.isStatic : false, modifiers, vFor];
        });
        return ["el", n.tag, flags, attrs, children];
      }
      case 2:
        return ["t", n.loc.source];
      case 3:
        return ["c", n.content];
      // Its expression as Vue reads it, its references decoded (`decodeHTML`)
      case 5:
        return ["i", n.loc.source, quotes(n.content.content) > quotes(n.loc.source.slice(2, -2))];
      default:
        throw new UnknownNode(`unexpected node type ${n.type}`);
    }
  }
  return nodes(ast.children);
}

/**
 * What Vue's parser drops even with `whitespace: "preserve"`:
 * whitespace-only text as the first or last child (outside `pre` and raw text), and the `v-pre` prop.
 */
/** `v-pre`, and `v-pre:a` / `v-pre.m`: the directive is named `pre`. */
const isVPre = (a: any) => /^v-pre(?:$|[:.])/.test(a[0]);

function vueNormalize(nodes: any[], keepEdges = false, svg = false, vPre = false, root = true): any[] {
  const blank = (n: any) => n[0] === "t" && /^[ \t\n\f\r]*$/.test(n[1]);
  const out = nodes.filter((n, i) => keepEdges || !blank(n) || (i > 0 && i < nodes.length - 1));
  for (const n of out) {
    if (n[0] !== "el") continue;
    // Only the outermost `v-pre` is a directive; nested ones are plain attributes Vue keeps.
    const opensVPre = !vPre && n[3].some(isVPre);
    if (opensVPre) n[3] = n[3].filter((a: any) => !isVPre(a));
    // `pre` and raw text are HTML-only in Vue (`<textarea>` in SVG is an element like any other).
    const inSvg = n[1] === "foreignObject" ? false : svg || n[1] === "svg";
    // A root block is raw text, unless it is a `<template>` in HTML.
    const htmlTemplate = n[1] === "template" && !n[3].some((a: any) => a[0] === "lang" && !["", "html", null].includes(a[1]));
    const raw = (root && !htmlTemplate) || (!svg && ["pre", "textarea", "title", "script", "style"].includes(n[1]));
    n[4] = vueNormalize(n[4], keepEdges || raw, inSvg, vPre || opensVPre, false);
  }
  return out;
}

/**
 * Our bogus comments as Vue drops them (but `</ x>`, which it keeps):
 * a text after one joins the text before it, so that text's source (what Vue's signature holds) spans the comment.
 */
function vueDropsBogus(nodes: any[]): any[] {
  const dropped = (n: any) => n?.[0] === "bc" && n[2] !== "</";
  const out: any[] = [];
  nodes.forEach((n, i) => {
    if (!dropped(n)) return out.push(n);
    const next = nodes.slice(i + 1).find((m) => !dropped(m));
    if (out.at(-1)?.[0] === "t" && next?.[0] === "t") out.at(-1)[1] += `<${n[2] === "<!" ? "!" : ""}${n[1]}>`;
  });
  return out;
}

/** Rewrites every node list of a signature, children first. */
function mapNodes(nodes: any[], f: (nodes: any[]) => any[]): any[] {
  for (const n of nodes) {
    if (n[0] === "el") {
      // Astro: an attribute's expression (`["{", code, chunks]`)
      for (const a of n[3]) if (Array.isArray(a[1]) && a[1][0] === "{") a[1][2] = a[1][2].map((chunk: any[]) => mapNodes(chunk, f));
      n[4] = mapNodes(n[4], f);
    }
    if (n[0] === "b") n[3] = mapNodes(n[3], f);
    if (n[0] === "icu") for (const c of n[3]) c[2] = mapNodes(c[2], f);
    if (n[0] === "{") n[2] = n[2].map((chunk: any[]) => mapNodes(chunk, f));
  }
  return f(nodes);
}

/** The oracles have no bogus comment kind. */
const bogusAsComment = (nodes: any[]) => nodes.map((n) => (n[0] === "bc" ? ["c", n[1]] : n));

// ---
// Dialects

/** `parser/tags.rs`'s implicit closing: the start tags that close an element opened right inside it. */
const P_CLOSERS = "address article aside blockquote div dl fieldset footer form h1 h2 h3 h4 h5 h6 header hgroup hr main nav ol p pre section table ul";
const RUBY = "rb rt rtc rp";
const ANGULAR_CLOSED_BY: Record<string, string> = {
  p: P_CLOSERS, thead: "tbody tfoot", tbody: "tbody tfoot", tfoot: "tbody", tr: "tr", td: "td th", th: "td th",
  li: "li", dt: "dt dd", dd: "dt dd", rb: RUBY, rt: RUBY, rp: RUBY, rtc: "rb rtc rp", optgroup: "optgroup", option: "option optgroup",
};
const ANGULAR_CLOSERS = [...new Set(Object.values(ANGULAR_CLOSED_BY).join(" ").split(" "))].join("|");

/** A void element stays open until the next token in angular-html-parser and Angular's compiler: a start tag right after it cannot close the void element's parent implicitly. */
const IMPLICIT_CLOSE_AFTER_VOID = new RegExp(`${VOID_TAG}<(?:${ANGULAR_CLOSERS})\\b`, "i");

/** A `<script` after `<!--` in a script, which hides its next `</script>` in browsers. */
const SCRIPT_ESCAPE = /<script\b[^>]*>(?:(?!<\/script)[^])*?<!--(?:(?!-->)[^])*?<script[\s/>]/i;
/** A quote, `<` or `=` in a tag name. */
const PUNCTUATION_IN_TAG_NAME = /<[a-zA-Z][^\s/>]*["'<=]/;
/** A start tag, up to any point outside its quoted values: a shape after it is in the tag, not in text or a quoted value. */
const TAG_BODY = `(?:[^<>"']|"[^"]*"|'[^']*')*?`;
const IN_START_TAG = `<[a-zA-Z]${TAG_BODY}`;
// JS comments, which an Astro expression without JS holds alone (`{/* c */}`)
const JS_COMMENTS = /\/\*[^]*?\*\/|\/\/[^\n]*/g;
/** ... in Astro, past its type arguments (`<C<T>`, unnested). */
const ASTRO_START_TAG = `<[a-zA-Z](?:[\\w$.-]|[^\\x00-\\x7f])*(?:\\s*<(?:[^<>"']|"[^"]*"|'[^']*')*>)?${TAG_BODY}`;

interface DialectSpec {
  tokens: readonly string[];
  /** The soup as a file of the dialect. */
  wrap: (body: string) => string;
  oracle: (source: string) => Sig;
  /** Our signature, as the oracle shapes it. */
  normalize: (sig: unknown[]) => unknown[];
  /** Mismatch shapes documented in DIVERGENCES.md (`runner:`), counted instead of failing. */
  quirks: Record<string, Shape>;
  /** Documented shapes whole-tag tokens never form, exempted in mutated inputs and files only (too broad for all). */
  mutationQuirks?: Record<string, Shape>;
  /** Constructs not parsed yet (AGENTS.md), counted apart from divergences. */
  pending?: Record<string, Shape>;
}

/** A pattern, or a predicate where a regex cannot follow the reading. */
export type Shape = RegExp | ((source: string) => boolean);

const WHATWG_CLOSED_BY: Record<string, string> = {
  ...ANGULAR_CLOSED_BY,
  tr: "tr tbody tfoot", optgroup: "optgroup hr", option: "option optgroup hr",
  caption: "colgroup thead tbody tfoot tr", colgroup: "colgroup thead tbody tfoot tr", head: "body",
};
const CLOSED_BY_PARENT = new Set("p tbody tfoot tr td th li dd rb rt rp rtc optgroup option head body caption colgroup".split(" "));

/** Whether a start tag closes other elements under WHATWG's optional end tags (HTML) than under `angular-html-parser`'s table. */
function whatwgClosing(source: string): boolean {
  const closes = (whatwg: boolean, el: string, name: string) =>
    ((whatwg ? WHATWG_CLOSED_BY : ANGULAR_CLOSED_BY)[el] ?? "").split(" ").includes(name);
  const stack: string[] = [];
  for (const [, end, raw, selfClosing] of source.matchAll(/<(\/?)([a-zA-Z][^\s/>]*)(?:[^>"']|"[^"]*"|'[^']*')*?(\/?)>/g)) {
    const name = raw.toLowerCase();
    if (end) {
      const i = stack.lastIndexOf(name);
      if (i !== -1) stack.length = i;
      continue;
    }
    let whatwg = stack.length;
    for (let i = stack.length - 1; i >= 0; i--) {
      if (closes(true, stack[i], name)) whatwg = i;
      if (!CLOSED_BY_PARENT.has(stack[i])) break;
    }
    const angular = stack.length > 0 && closes(false, stack.at(-1)!, name) ? stack.length - 1 : stack.length;
    if (whatwg !== angular) return true;
    stack.length = whatwg;
    if (!VOID.has(name) && !selfClosing) stack.push(name);
  }
  return false;
}


/** The character references ours reads decoded (`unit` in `parser/angular/expression.rs`), a number's aside: the names of an ASCII character or NBSP.
 * Any other one it reads as no character of the grammar, as Angular does (it reports one outside a string). */
const READ_REFERENCES: Record<string, string> = {
  Tab: "\t", NewLine: "\n", nbsp: "\u00a0", NonBreakingSpace: "\u00a0", excl: "!", quot: '"', QUOT: '"', num: "#", dollar: "$",
  percnt: "%", amp: "&", AMP: "&", apos: "'", lpar: "(", rpar: ")", ast: "*", midast: "*", plus: "+", comma: ",", period: ".",
  sol: "/", colon: ":", semi: ";", lt: "<", LT: "<", equals: "=", gt: ">", GT: ">", quest: "?", commat: "@", lsqb: "[",
  lbrack: "[", bsol: "\\", rsqb: "]", rbrack: "]", Hat: "^", lowbar: "_", UnderBar: "_", grave: "`", DiacriticalGrave: "`",
  lcub: "{", lbrace: "{", verbar: "|", vert: "|", VerticalLine: "|", rcub: "}", rbrace: "}",
};

/** `code` (an attribute's value, a text's) as Angular's expression parser reads it, its character references decoded:
 * a number's, one of `READ_REFERENCES`, any other as a character no grammar reads (U+FFFD). */
function decodeReferences(code: string): string {
  return code.replace(/&([A-Za-z0-9#]+);/g, (reference, name: string) => {
    if (name[0] !== "#") return READ_REFERENCES[name] ?? "\ufffd";
    const hex = name[1] === "x" || name[1] === "X";
    const point = parseInt(name.slice(hex ? 2 : 1), hex ? 16 : 10);
    return Number.isNaN(point) ? reference : point <= 0x10ffff ? String.fromCodePoint(point) : "\ufffd";
  });
}

/** The quotes in `code`, to tell a reference that decodes to one (`Interpolation::decodes_quote`). */
function quotes(code: string): number {
  return (code.match(/["']/g) ?? []).length;
}

/** Ours reads an attribute's or a text's expression decoded, its texts as written: decoded too, they are the oracle's ([`decodeReferences`]).
 * A reading is the last of a node's or an attribute's slots. */
function decodedReadings(nodes: any[]): any[] {
  const deep = (x: any): any => (typeof x === "string" ? decodeReferences(x) : Array.isArray(x) ? x.map(deep) : x);
  const last = (x: any[]) => [...x.slice(0, -1), deep(x.at(-1))];
  return nodes.map((n) => {
    if (n[0] === "i") return last(n);
    if (n[0] !== "el") return n;
    return [n[0], n[1], n[2], n[3].map((a: any) => (a.length > 2 ? last(a) : a)), n[4]];
  });
}

/**
 * Ours in the shape of Angular's AST (DIVERGENCES.md "How Angular's AST holds a node"): it drops doctypes,
 * the bogus comments `<!` opens, which it reads as doctypes, and the ones `<?` opens, processing instructions;
 * it reads CDATA as text, and trims comments.
 */
function angularShape(nodes: any[]): any[] {
  const out = nodes
    .filter((n) => n[0] !== "d" && !(n[0] === "bc" && (n[2] === "<!" || n[2] === "<?")))
    .map((n) => (n[0] === "x" ? ["t", n[1].slice(9, -3)] : n));
  return bogusAsComment(mergeTexts(out)).map((n) => {
    if (n[0] === "c") return ["c", n[1].replace(/\r\n?/g, "\n").trim()];
    // Its lexer skips the whitespace at the start of a case
    if (n[0] === "icu") {
      for (const c of n[3]) {
        const first = c[2][0];
        if (first?.[0] !== "t") continue;
        first[1] = first[1].replace(/^[\t-\r \xa0]+/, "");
        if (first[1] === "") c[2].shift();
      }
    }
    // Its lexer reads `{{ }}` in RCDATA as text; its compiler binds it all the same, as we read it
    if (n[0] === "el" && ["textarea", "title"].includes(n[1].toLowerCase())) return [...n.slice(0, 4), mergeTexts(n[4], true)];
    return n;
  });
}


const SVELTE_TOKENS = [
  ...TEXT.filter((t) => !["<", "{"].includes(t)), "&lt;", "&#123;",
  "<div>", "<span>", "<p>", "<ul>", "<li>", "<table>", "<tr>", "<td>", "<dl>", "<dt>", "<dd>", "<select>", "<option>",
  "<C>", "<Card.Header>", "<my-el>", "<Foo-bar>", "<my-el.x>", "<DIV>", "<div/>", "<C />", "<br>", "<br/>", "<input>", "<keygen>", "<slot>",
  "<div a=1 b=\"x y\" c='z' d>", "<a href=/>", "<div\n  a\n>", "<pre>", "<pre>\n", "<textarea>{a} <b></textarea>", "<textarea>\nx</textarea>",
  "<svg>", "<math>", "<!-- c -->", "<!-- {a} -->", "<!doctype html>", "</ div>", "<!x>", "</!x>", "<![CDATA[x]]>", "<!doctypehtml>",
  "<svelte:element this={tag}>", "<svelte:element this=\"div\" a>", "<svelte:boundary>", "<template shadowrootmode=\"open\">", "<template>", "<svelte:component this={C} a>", "<svelte:self a>",
  "<script>let a = '{';</script>", "<script lang=\"ts\">let a: T = 1;</script>", "<script generics=\"T extends A<B>\" lang=\"ts\">let a: T = 1;</script>", "<script module>a</script >", "<script context=\"module\">a</script>", "<svelte:head>", "<svelte:window />", "<svelte:body />", "<style>p { color: red; }</style>",
  "<style>p::after { content: \"</style>\"; }</style>", "<style lang=\"scss\">a { b: c; }</style>",
  // Tags, and what the lexer skips or tells apart
  "{a}", "{ a }", "{a.b}", "{a ? b : c}", "{\"}\"}", "{'{'}", "{`${a}}`}", "{(/}/.test(a))}", "{a / b}", "{a // }\n}", "{a /* } */}",
  "{/* c */ a}", "{// c\na}", "{a, b}", "{() => { if (a) /}/.test(b) }}", "{x as A<B> / 2}", "{{a: 1}}", "{[a, {b}]}",
  "{@html a}", "{@html `<p>`}", "{ @html a }", "{@render a()}", "{@render a?.()}", "{@debug}", "{@debug a, b}",
  "{@const a = b}", "{@const { a = 1 } = b}", "{@const [a, b] = c}", "{@const a = (b, c)}", "{@const a = b ? c : d}",
  "{let a = 1}", "{const a = $state(0)}", "{let a = 1, b = 2}", "{let a = 1;}", "{let [a] = b}", "{let$a}", "{type}", "{letter}",
  // Blocks: an opener's `{/…}` comes as an element's end tag does, its branches in whole blocks
  "{#if a}", "{#if a > b}", "{ #if a}", "{#each xs as x}", "{#each xs as x, i (x.id)}", "{#each xs as { a, b = c }}", "{#each xs as [a, b], i}",
  "{#each xs, i}", "{#each xs}", "{#each xs as as}", "{#each xs/as [a, b], i}", "{#await c ? then : d then r}",
  "{#await p as Promise<T> then v}", "{#each xs as Array<T> as x}", "{#each xs as x: A.new (x)}", "{#each xs as x: (Foo) (x.id)}", "{#each xs as x: import(\"a\").T}", "{#each xs as x: keyof (A)}", "{#each xs as x: A extends (infer U)[] ? U : never, i (x)}", "{#each xs as x: `a${B}` (x)}", "{#each a.as as b}", "{#each Array.from({ length: n }) as _, i}", "{#each xs as x (x)}",
  "{#await p}", "{#await p then v}", "{#await p catch e}", "{#await p then}", "{#await a.then(b)}", "{#key a}",
  "{#snippet s()}", "{#snippet s(a, { b = 1 })}", "{#snippet s(a = \"(\")}",
  "{#if a}x{:else if b}y{:else}z{/if}", "{#if a}x{:else\nif b}y{/if}", "{#if a}{:else}{/if }", "{#each xs as x}{x}{:else}none{/each}",
  "{#await p}w{:then v}{v}{:catch e}{e}{/await}", "{#await p}{:then}{/await}", "{#await p then { a }}{a}{:catch}c{/await}",
  // Attributes
  "<p a={b}>", "<p a=\"{b}\">", "<p a=\"x {b} y\">", "<p a=x{b}y>", "<p {a}>", "<p { a }>", "<p {...a}>", "<p {@attach a}>",
  "<p a={b} {c} {...d}>", "<p title=\"{a ? \"x\" : 'y'}\">", "<p a=\"}\">", "<p a=\"{'\"'}\">", "<p a={b}c>", "<p a = {b}>",
  "<input bind:value={v}>", "<input bind:value>", "<p on:click={f}>", "<p on:click|once|preventDefault={f}>", "<p on:click>",
  "<p class:a>", "<p class:a={b}>", "<p style:color=\"red\">", "<p style:color={c}>", "<p style:color|important=\"red {c}\">",
  "<p use:a>", "<p use:a={b}>", "<p transition:fade>", "<p in:fly|global={{ y: 10 }}>", "<C let:item>", "<p animate:flip>",
  "<p // c\n a>", "<p /* c > d */ a>", "<p a // c\n>", "<p a{b}>", "<p {a}b>",
];

/** A piece of JS without the whitespace, comments and parentheses around it, which Svelte's AST leaves out of its node. */
function bare(code: string | null): string | null {
  if (code === null) return null;
  let s = code;
  for (;;) {
    const t = s
      .replace(/^(?:\s|\/\*[^]*?\*\/|\/\/[^\n]*\n)+/, "")
      .replace(/(?:\s|\/\*(?:(?!\/\*)[^])*?\*\/|\/\/[^\n'"`]*)+$/, "");
    const wrapped = t.startsWith("(") && t.endsWith(")") && (() => {
      let depth = 0;
      for (let i = 0; i < t.length - 1; i++) {
        if (t[i] === "(") depth++;
        else if (t[i] === ")" && --depth === 0) return false;
      }
      return true;
    })();
    const next = wrapped ? t.slice(1, -1) : t;
    if (next === s) return s;
    s = next;
  }
}

/** Svelte's `parse`, its AST as ours: what it takes out of the fragment (root scripts, the style, `<svelte:options>`) back in place, an `else if` nested in its `{:else}`. */
function svelteOracle(source: string): Sig {
  let ast: any;
  try {
    ast = parseSvelte(source, { modern: true });
  } catch (e: any) {
    return `error: ${e.code ?? e.message}`;
  }
  const taken = [ast.instance, ast.module, ast.css, ast.options?.__raw__].filter(Boolean);
  const nodes = [...ast.fragment.nodes, ...taken].sort((a: any, b: any) => a.start - b.start);
  return svelteNodes(source, nodes);
}

function svelteNodes(source: string, nodes: any[] | undefined | null): any[] {
  return (nodes ?? []).flatMap((n) => bangElement(source, n) ?? [svelteNode(source, n)]);
}

/** An element its compiler names `!x` but `!doctype`, as the page reads what it writes of it, and ours:
 * bogus comments around its children, `<!doctype…>` a doctype (DIVERGENCES.md#elements-named-with-an-exclamation-mark). */
function bangElement(source: string, n: any): unknown[] | null {
  if (n.type !== "RegularElement" || !n.name.startsWith("!") || /^!doctype$/i.test(n.name)) return null;
  const gt = source.indexOf(">", n.start);
  const open = /^!doctype/i.test(n.name) ? ["d", source.slice(n.start, gt + 1)] : ["bc", source.slice(n.start + 2, gt), "<!"];
  // Its own end tag, no child's it ends with
  const close = n.fragment.nodes.at(-1)?.end !== n.end && /<\/(![^>]*)>$/.exec(source.slice(n.start, n.end));
  return [open, ...svelteNodes(source, n.fragment.nodes), ...(close ? [["bc", close[1], "</"]] : [])];
}

function svelteNode(source: string, n: any): unknown[] {
  const raw = source.slice(n.start, n.end);
  const text = (node: any) => (node ? bare(source.slice(node.start, node.typeAnnotation?.end ?? node.end)) : null);
  const fragment = (f: any) => (f ? svelteNodes(source, f.nodes) : null);
  switch (n.type) {
    case "Text":
      return ["t", raw];
    case "Comment":
      return ["c", n.data];
    case "ExpressionTag":
      return ["st", "{", raw];
    case "HtmlTag":
      return ["st", "html", raw];
    case "RenderTag":
      return ["st", "render", raw];
    case "DebugTag":
      return ["st", "debug", raw];
    case "DeclarationTag":
      return ["st", "decl", raw];
    case "ConstTag": {
      const { id, init } = n.declaration.declarations[0];
      return ["st", "const", raw, text(id), text(init)];
    }
    case "IfBlock":
      return ["if", raw, text(n.test), n.elseif, fragment(n.consequent), fragment(n.alternate)];
    case "EachBlock":
      return ["each", raw, text(n.expression), text(n.context), n.index ?? null, text(n.key), fragment(n.body), fragment(n.fallback)];
    case "AwaitBlock":
      return ["await", raw, text(n.expression), text(n.value), text(n.error), fragment(n.pending), fragment(n.then), fragment(n.catch)];
    case "KeyBlock":
      return ["key", raw, text(n.expression), fragment(n.fragment)];
    case "SnippetBlock":
      return ["snippet", raw, n.expression.name, n.typeParams?.trim() ?? null, fragment(n.body)];
  }
  if (/^!doctype$/i.test(n.name)) return ["d", raw];
  const name = n.type === "Script" ? "script" : n.type === "StyleSheet" ? "style" : n.name;
  let children: unknown[][];
  if (n.type === "Script" || n.type === "StyleSheet") {
    const start = n.content.start;
    const end = n.type === "Script" ? source.lastIndexOf("</", n.end - 1) : n.content.end;
    children = start < end ? [["t", source.slice(start, end)]] : [];
  } else {
    // An empty `script`'s or `style`'s text aside
    children = svelteNodes(source, n.fragment?.nodes).filter((c) => !(c[0] === "t" && c[1] === ""));
  }
  const lf = IGNORES_FIRST_LF.has(name) && leadingLf(children);
  // `/>`, but an unquoted value's `/` (`<a href=/>`)
  const valueSlash = n.attributes.some((a: any) => a.end >= n.end - 1);
  let flags = children.length === 0 && raw.endsWith("/>") && !valueSlash ? "/" : "";
  // An end tag its last child ends at is the child's (an element an ancestor's end tag closes ends where the child does)
  const lastEnd = n.fragment?.nodes?.at(-1)?.end;
  if (lastEnd !== n.end && new RegExp(`</${name.replace(/[.$]/g, "\\$&")}\\s*>$`).test(raw)) flags += "e";
  if (lf) flags += "lf";
  if (["Component", "SvelteComponent", "SvelteSelf"].includes(n.type)) flags += "c";
  if (n.type === "Script" || n.type === "StyleSheet") flags += "r";
  if (["SvelteHead", "SvelteOptions", "SvelteWindow", "SvelteDocument", "SvelteBody"].includes(n.type)) flags += "m";
  if (n.type === "Script" && n.context === "module") flags += "M";
  return ["el", name, flags, n.attributes.map((a: any) => svelteAttribute(source, a)), children];
}

function svelteAttribute(source: string, a: any): unknown[] {
  if (a.type === "SpreadAttribute") return ["...", bare(source.slice(a.expression.start, a.expression.end))];
  if (a.type === "AttachTag") return ["@attach", bare(source.slice(a.expression.start, a.expression.end))];
  const code = (e: any) => bare(source.slice(e.start, e.end));
  if (a.type === "Attribute" && source[a.start] === "{" && a.value?.type === "ExpressionTag") return ["{}", code(a.value.expression)];
  const name = /^[^\s/>"'=]+/.exec(source.slice(a.start))![0];
  let at = a.start + name.length;
  while (/\s/.test(source[at] ?? "")) at++;
  let value: string | null = null;
  if (source[at] === "=") {
    at++;
    while (/\s/.test(source[at] ?? "")) at++;
    value = stripQuotes(source.slice(at, a.end));
  }
  const chunks = a.type === "Attribute" || a.type === "StyleDirective" ? (a.value === true ? [] : [a.value].flat()) : [];
  const codes = a.type === "Attribute" || a.type === "StyleDirective"
    ? chunks.filter((c: any) => c.type === "ExpressionTag").map((c: any) => code(c.expression))
    : value === null ? [] : [code(a.expression)];
  return [name, value, codes];
}

/** Ours in the shape of Svelte's AST: a block's branches nested, parts bare, start-tag comments dropped,
 * a plain attribute with no codes, `svelte:element`'s and `svelte:component`'s `this` taken out (its AST holds it apart). */
function svelteShape(nodes: any[]): any[] {
  const out: any[] = [];
  for (let i = 0; i < nodes.length; i++) {
    const n = nodes[i];
    if (n[0] === "el") {
      const attrs = n[3]
        .filter((a: any) => !(a[0] === "comment" && /^\/[/*]/.test(a[1] ?? "")))
        .map((a: any) => (["{}", "...", "@attach"].includes(a[0]) ? [a[0], bare(a[1])] : [a[0], a[1], (a[2] ?? []).map(bare)]));
      if (["svelte:element", "svelte:component"].includes(n[1])) {
        const i = attrs.findIndex((a: any) => a[0] === "this");
        if (i !== -1) attrs.splice(i, 1);
      }
      out.push(["el", n[1], n[2], attrs, svelteShape(n[4])]);
    } else if (n[0] === "st") {
      out.push(n[1] === "const" ? [...n.slice(0, 3), bare(n[3]), bare(n[4])] : n);
    } else if (n[0] === "sb") {
      // Its closing tag: what its source holds after its branches'
      const branches = n[3];
      out.push(svelteBlock(branches, n[2].slice(branches.map((b: any) => b[2]).join("").length)));
    } else {
      out.push(n);
    }
  }
  return out;
}

/** A block's branches (`["br", kind, raw, parts, children]`), and its closing tag `close`, as Svelte's node. */
function svelteBlock(branches: any[], close: string): unknown[] {
  const raw = branches.map((b) => b[2]).join("") + close;
  const [first, ...rest] = branches;
  const children = (b: any) => (b ? svelteShape(b[4]) : null);
  const find = (kind: string) => rest.find((b) => b[1] === kind);
  switch (first[1]) {
    case "if":
    case "elseif": {
      const alternate = rest.length === 0 ? null : rest[0][1] === "elseif" ? [svelteBlock(rest, close)] : children(rest[0]);
      return ["if", raw, bare(first[3][0]), first[1] === "elseif", children(first), alternate];
    }
    case "each": {
      const [expression, pattern, index, key] = first[3];
      return ["each", raw, bare(expression), bare(pattern), index, bare(key), children(first), children(find("else"))];
    }
    case "await": {
      const [expression, inline, pattern] = first[3];
      const then = inline === "then" ? first : find("then");
      const caught = inline === "catch" ? first : find("catch");
      const value = inline === "then" ? pattern : (then?.[3][0] ?? null);
      const error = inline === "catch" ? pattern : (caught?.[3][0] ?? null);
      return ["await", raw, bare(expression), bare(value), bare(error), inline ? null : children(first), children(then), children(caught)];
    }
    case "key":
      return ["key", raw, bare(first[3][0]), children(first)];
    default:
      return ["snippet", raw, first[3][0], first[3][1], children(first)];
  }
}

/** Svelte's compiler parses the source with its trailing whitespace trimmed. */
function trimEnd(nodes: any[]): any[] {
  const last = nodes.at(-1);
  if (last?.[0] === "t") {
    const text = last[1].trimEnd();
    if (text === "") nodes.pop();
    else last[1] = text;
  }
  return nodes;
}

/** A void element's end tag, which Vue and Astro drop. */
const VOID_END_TAG = new RegExp(`<\\/[ \\t\\n\\f\\r]*(?:${[...VOID].join("|")})(?=[\\s/>])`);
/** Void elements' end tags, and nothing else. */
const VOID_END_TAGS = new RegExp(`^(?:${VOID_END_TAG.source}[^>]*>)+$`);

export const DIALECTS: Record<string, DialectSpec> = {
  html: {
    tokens: HTML_TOKENS,
    wrap: (body) => body,
    oracle: angularHtmlParserSig,
    normalize: (sig) => mapNodes(sig, bogusAsComment),
    quirks: {
      // `</` and whitespace open a bogus comment; angular-html-parser reads `</ div >` as an end tag.
      "</ whitespace": /<\/[ \t\n\f\r]/,
      // angular-html-parser does not close a void element before a doctype either.
      "doctype after void": new RegExp(`${VOID_TAG}<!doctype`, "i"),
      "implicit close after void": IMPLICIT_CLOSE_AFTER_VOID,
      // Its tokenizer cannot see the namespace, so SVG `<title>` is raw text there, against its own tag table.
      "svg title": /<svg\b(?:(?!<\/svg>)[^])*<title/i,
      // It reads `<html:style>` as `style`, and `<svg:rect>` as SVG.
      "namespace prefix": /<[a-zA-Z][^\s/>:]*:[^\s/>]/,
      // Implicit end tags follow WHATWG's optional tags, through omittable ancestors.
      "WHATWG optional end tags": whatwgClosing,
    },
    // What angular-html-parser reads otherwise, as mutations form it.
    mutationQuirks: {
      // It closes a comment at `-->` only ...
      "--!>": /--!>/,
      // ... and ends a script at its first `</script>`, even after `<!-- <script`.
      "script escape": SCRIPT_ESCAPE,
      "/> on non-void": new RegExp(`<(?!(?:${[...VOID].join("|")})[\\s/>])[a-zA-Z][^\\s/>]*(?:\\s[^<>]*)?/>`, "i"),
      "= starts an attribute name": /<[a-zA-Z][^<>]*[\s"']=/,
      "unquoted value with a quote or =": new RegExp(`${IN_START_TAG}=[ \\t\\n\\f\\r]*[^\\s"'>][^\\s>]*["'=]`),
      "empty comment": /<!---?>/,
      "raw text end after whitespace": /<\/[ \t\n\f\r]+(?:script|style|textarea|title)\b/i,
      // A quote, `<` or `=` in a tag name, or a quote or `<` in an attribute name (after `= ` it is a value, not a name)
      "punctuation in a name": new RegExp(`${PUNCTUATION_IN_TAG_NAME.source}|${IN_START_TAG}(?<![=\\s])\\s+[^\\s/>="'<]*["'<]`),
      // It reads Angular's bracketed attribute names in HTML too.
      "bracketed attribute name": /\s\[[^\n=]*>/,
    },
  },
  angular: {
    tokens: ANGULAR_TOKENS,
    wrap: (body) => body,
    oracle: angularCompilerSig,
    normalize: (sig) => mapNodes(mapNodes(sig, angularShape), decodedReadings),
    quirks: {
      "implicit close after void": IMPLICIT_CLOSE_AFTER_VOID,
      // ... and an ICU expression right after it becomes its child.
      "ICU after void": new RegExp(`${VOID_TAG}\\{(?!\\{)`, "i"),
      // Its lexer starts `@let` in an ICU case where a token starts.
      "@let in an ICU case": /\{[^{}]*,[^{}]*,[^]*\{[^]*@let\s/,
      // Angular reads the whitespace after a body-less `@case` into its span.
      "fallthrough case": /@(?:case|default)\b(?:[^{}@]*?\))?[ \t\n\f\r]+@/,
    },
    mutationQuirks: {
      // Angular ends a tag name at `= < ' "` too; ours, printed as written, keeps them in it.
      "punctuation in a name": PUNCTUATION_IN_TAG_NAME,
    },
  },
  vue: {
    tokens: VUE_TOKENS,
    wrap: (body) => `<template>${body}</template>\n`,
    oracle: vueOracle,
    // Vue drops the bogus comments a `<!` or `<?` opens; we keep them, as all content.
    normalize: (sig) => vueNormalize(mapNodes(sig, (nodes) => mergeTexts(bogusAsComment(vueDropsBogus(nodes))))),
    quirks: {
      // Vue skips whitespace after `</` in a bogus comment's content.
      "</ whitespace": /<\/[ \t\n\f\r]/,
      // Inside `v-pre`, Vue names `v-bind:` without its colon, and drops its value.
      "directive without argument in v-pre": /\bv-pre\b[^]*\sv-[^\s=>/:]+:(?=[\s=>/])/,
      // Vue drops a void element's end tag; we keep it in the text.
      "</br>": VOID_END_TAG,
    },
    mutationQuirks: {
      // Vue's parser ends a script at its first `</script>`; its compiler reports any script in a template.
      "script escape": SCRIPT_ESCAPE,
      // A root `<html>` or `<!doctype html>` makes the file HTML, as Prettier reads it.
      "html page": /<html\b|<!doctype\s+html\b/i,
      // Vue drops a bogus comment `<!` opens, or reads it as text or on to a later `>`.
      "bogus comment": /<!(?!--|\[CDATA\[)/i,
    },
  },
  astro: {
    tokens: ASTRO_TOKENS,
    wrap: (body) => body,
    oracle: astroOracle,
    normalize: (sig) => mapNodes(sig, (nodes) => mergeTexts(astroShape(nodes))),
    quirks: {
      // Astro drops a void element's end tag; we keep it in the text.
      "</br>": VOID_END_TAG,
      // It reads a `<!` opening an expression's code as code and the rest as its markup's text (DIVERGENCES.md#bogus-comments-and-cdata-in-astro); we read it all as code.
      "<! opening an expression": /\{\s*<!(?!--)/,
      // It ends an attribute name at a `<`.
      "punctuation in a name": new RegExp(`${IN_START_TAG}\\s[^\\s/>="'<]+<`),
      // We report a quote in an attribute name (DIVERGENCES.md#quotes-in-attribute-names); it reads one as part of it.
      // A name after whitespace, an expression value or a comment, right after a quoted value or the tag's name (`<p'/>`, `<scr!'pt/>`); `=` a name of its own before it (`<a ='b'>`)
      "quote in an attribute name": new RegExp(`${ASTRO_START_TAG}(?:[\\s}/]=?|(?<=["'>\\w$.-]))[^\\s/>="'<]*["']`),
      // It drops the text after a `<script/>` up to the next tag.
      "text after <script/>": new RegExp(`<script\\b${TAG_BODY}\\/>[^<]`),
      // We report a `<` or `/` in a raw text element's end tag; it ends the tag there inside an element, at its `>` outside one.
      "< or / in a raw end tag": /<\/(?:script|style)[^>]*[</]/,
      // We report a `/` no `>` follows in a start tag (DIVERGENCES.md#slash-in-a-start-tag); it reads one before a `=` as an attribute name, and ends a self-closing tag at one before whitespace and a `>`.
      // A start-tag comment's is no such slash.
      "slash in a start tag": new RegExp(`${ASTRO_START_TAG}(?<![/*])\\/(?![>/*])`),
      // We end type arguments at a `>` an invalid type holds (DIVERGENCES.md#type-arguments-its-typescript-parser-recovers-from); its TypeScript parser reads on.
      "invalid type arguments": /<[a-zA-Z][\w$.:-]*\s*<[^<>]*\)\s*>/,
      // We report a raw text element without its end tag; in an element, it reads it empty and the markup after it as markup, or reports text after it.
      "raw text without its end tag": /<(script|style)\b[^>]*>(?![^]*<\/\1)/,
    },
  },
  svelte: {
    tokens: SVELTE_TOKENS,
    wrap: (body) => body,
    oracle: svelteOracle,
    normalize: (sig) => trimEnd(svelteShape(sig)),
    quirks: {
      // Its compiler reads a root script's or style's unclosed quote as an unquoted value; we report it (DIVERGENCES.md#an-unclosed-quote-in-a-root-scripts-or-styles-attribute).
      "unclosed quote in a root attribute": /<(script|style)(?:\s+[^\s=>"']+(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s"'>]+))?)*\s+[^\s=>"']+\s*=\s*["'][^"'>]*>/,
      // Its compiler closes a root style at the first `</style` between its CSS rules, the `>` optional; we close it at the first `</style`, `>` required (DIVERGENCES.md#how-a-root-style-closes).
      // Its compiler's `!x` element holds what follows, which HTML's implicit closing then reads otherwise than the page (and ours), past what `bangElement` maps
      // (DIVERGENCES.md#elements-named-with-an-exclamation-mark).
      "element named !x": /<!(?!doctype(?![a-z]))[a-z]/i,
      // Its compiler reads a slot in a `shadowrootmode` element as HTML's, which an ancestor's end tag closes; we report it (DIVERGENCES.md#a-slot-in-a-declarative-shadow-root).
      "open slot in a shadow root": /shadowrootmode[^]*<slot\b/i,
      "root style closed at its first </style": (source) => {
        if (/<style\b[^]*?<\/style(?!\s*>)/.test(source)) return true;
        // Where its CSS parser closed the root style, past the first `</style`
        try {
          const css = parseSvelte(source, { modern: true }).css;
          return css != null && source.indexOf("</style", css.content.start) !== css.content.end;
        } catch {
          return false;
        }
      },
    },
  },
};



export function ours(dialect: string, inputs: string[]): Sig[] {
  const build = spawnSync("cargo", ["build", "-q", "-p", "sig"], { cwd: ROOT, encoding: "utf8" });
  if (build.status !== 0) throw new Error(build.stderr);
  const r = spawnSync(BIN, [dialect], { input: JSON.stringify(inputs), encoding: "utf8", maxBuffer: 1 << 28 });
  if (r.status !== 0) throw new Error(`sig-batch failed (a panic?):\n${r.stderr}`);
  return JSON.parse(r.stdout);
}

/** The first shape of `table` that `source` has. */
export const matchShape = (table: Record<string, Shape>, source: string) =>
  Object.keys(table).find((name) => {
    const shape = table[name];
    return typeof shape === "function" ? shape(source) : shape.test(source);
  });
