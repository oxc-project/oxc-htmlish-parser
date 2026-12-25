# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.0.22](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.21...oxc-htmlish-parser-v0.0.22) - 2026-12-25

### Other

- port parser workflows ([#8](https://github.com/oxc-project/oxc-htmlish-parser/pull/8))

## [0.0.21](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.20...oxc-htmlish-parser-v0.0.21) - 2026-12-17

### Added

- [**breaking**] read Svelte's module script, `preserveWhitespace` and root-only meta elements, and tell JS facts in `js` ([#86](https://github.com/oxc-project/oxc-htmlish-parser/pull/86))
- *(angular)* [**breaking**] tell the blocks Angular connects to a primary one ([#87](https://github.com/oxc-project/oxc-htmlish-parser/pull/87))

### Other

- *(astro)* read Astro's markup, tags and text in `astro/` ([#84](https://github.com/oxc-project/oxc-htmlish-parser/pull/84))

## [0.0.20](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.19...oxc-htmlish-parser-v0.0.20) - 2026-12-15

### Added

- *(svelte)* [**breaking**] parse Svelte components ([#82](https://github.com/oxc-project/oxc-htmlish-parser/pull/82))

## [0.0.19](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.18...oxc-htmlish-parser-v0.0.19) - 2026-12-14

### Added

- *(astro)* read a `}` no expression takes as text, and a `/` after a type's `>` as a division ([#80](https://github.com/oxc-project/oxc-htmlish-parser/pull/80))

## [0.0.18](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.17...oxc-htmlish-parser-v0.0.18) - 2026-12-11

### Fixed

- *(astro)* read a regular expression after a statement's head, and `of` as a variable outside a `for` head ([#78](https://github.com/oxc-project/oxc-htmlish-parser/pull/78))

## [0.0.17](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.16...oxc-htmlish-parser-v0.0.17) - 2026-12-10

### Added

- *(angular)* [**breaking**] read Angular 22.3's `++` and `--`, follow its latest release ([#75](https://github.com/oxc-project/oxc-htmlish-parser/pull/75))
- *(astro)* [**breaking**] tell a spread child, and a spread after comments ([#73](https://github.com/oxc-project/oxc-htmlish-parser/pull/73))

## [0.0.16](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.15...oxc-htmlish-parser-v0.0.16) - 2026-12-09

### Fixed

- *(parser)* end an Astro tag name where its compiler does, at a character no JSX name holds ([#71](https://github.com/oxc-project/oxc-htmlish-parser/pull/71))

## [0.0.15](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.14...oxc-htmlish-parser-v0.0.15) - 2026-12-07

### Added

- *(astro)* [**breaking**] tell an expression whose code holds a comma in no bracket ([#66](https://github.com/oxc-project/oxc-htmlish-parser/pull/66))

## [0.0.14](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.13...oxc-htmlish-parser-v0.0.14) - 2026-12-07

### Added

- *(astro)* [**breaking**] tell a spread attribute and an Astro expression's kind ([#64](https://github.com/oxc-project/oxc-htmlish-parser/pull/64))

## [0.0.13](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.12...oxc-htmlish-parser-v0.0.13) - 2026-12-04

### Added

- *(astro)* tell the elements Astro's compiler renders as a component or a slot ([#62](https://github.com/oxc-project/oxc-htmlish-parser/pull/62))
- *(parser)* [**breaking**] parse Astro fragments, start-tag comments and type arguments ([#58](https://github.com/oxc-project/oxc-htmlish-parser/pull/58))
- *(parser)* [**breaking**] parse Astro expressions ([#56](https://github.com/oxc-project/oxc-htmlish-parser/pull/56))
- *(parser)* [**breaking**] add the Astro dialect, its markup and frontmatter ([#55](https://github.com/oxc-project/oxc-htmlish-parser/pull/55))

### Other

- *(parser/angular)* [**breaking**] drop the Angular pipe fields the formatter no longer reads ([#60](https://github.com/oxc-project/oxc-htmlish-parser/pull/60))

## [0.0.12](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.11...oxc-htmlish-parser-v0.0.12) - 2026-12-02

### Added

- *(parser/angular)* read `@defer`'s `when` and `on` triggers ([#50](https://github.com/oxc-project/oxc-htmlish-parser/pull/50))

### Other

- *(parser)* [**breaking**] group Angular modules under `parser/angular/` and prefix Angular-only AST types ([#51](https://github.com/oxc-project/oxc-htmlish-parser/pull/51))

## [0.0.11](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.10...oxc-htmlish-parser-v0.0.11) - 2026-11-25

### Added

- *(parser)* read whether a `{{ }}`'s reference decodes to a quote ([#46](https://github.com/oxc-project/oxc-htmlish-parser/pull/46))

## [0.0.10](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.9...oxc-htmlish-parser-v0.0.10) - 2026-11-25

### Added

- *(parser/angular)* read what a nested pipe's parens are part of ([#43](https://github.com/oxc-project/oxc-htmlish-parser/pull/43))

## [0.0.9](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.8...oxc-htmlish-parser-v0.0.9) - 2026-11-20

### Added

- *(parser/angular)* mark spread in nested pipe ([#39](https://github.com/oxc-project/oxc-htmlish-parser/pull/39))

### Fixed

- *(parser/angular)* read character references in an expression as its compiler does ([#40](https://github.com/oxc-project/oxc-htmlish-parser/pull/40))

## [0.0.8](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.7...oxc-htmlish-parser-v0.0.8) - 2026-11-20

### Added

- *(parser/angular)* parse Angular nested pipe ([#35](https://github.com/oxc-project/oxc-htmlish-parser/pull/35))

### Fixed

- *(parser)* read escaped quote in Angular attr ([#37](https://github.com/oxc-project/oxc-htmlish-parser/pull/37))
- *(parser/angular)* report unclosed ICU at the end ([#36](https://github.com/oxc-project/oxc-htmlish-parser/pull/36))

## [0.0.7](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.6...oxc-htmlish-parser-v0.0.7) - 2026-11-17

### Added

- *(parser)* parse more Angular syntaxes ([#30](https://github.com/oxc-project/oxc-htmlish-parser/pull/30))

## [0.0.6](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.5...oxc-htmlish-parser-v0.0.6) - 2026-11-17

### Added

- *(parser)* parse Angular microsyntax and expressions ([#27](https://github.com/oxc-project/oxc-htmlish-parser/pull/27))

## [0.0.5](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.4...oxc-htmlish-parser-v0.0.5) - 2026-11-16

### Added

- *(parser)* implement Angular dialect ([#25](https://github.com/oxc-project/oxc-htmlish-parser/pull/25))

## [0.0.4](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.3...oxc-htmlish-parser-v0.0.4) - 2026-11-13

### Added

- *(parser)* split Vue v-for value as AST ([#23](https://github.com/oxc-project/oxc-htmlish-parser/pull/23))

### Fixed

- *(parser)* read v-pre with argument and slot dots ([#24](https://github.com/oxc-project/oxc-htmlish-parser/pull/24))

### Other

- bump Angular's oracle to 22.2.5, keep quirk shapes inside a start tag ([#19](https://github.com/oxc-project/oxc-htmlish-parser/pull/19))
- check attribute invariants, tighten the differential's pending ([#17](https://github.com/oxc-project/oxc-htmlish-parser/pull/17))

## [0.0.3](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.2...oxc-htmlish-parser-v0.0.3) - 2026-11-05

### Fixed

- *(parser)* read Vue's raw text tags by its tokenizer's case rule ([#13](https://github.com/oxc-project/oxc-htmlish-parser/pull/13))

## [0.0.2](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.1...oxc-htmlish-parser-v0.0.2) - 2026-11-02

### Added

- *(parser)* add Xhtml dialect ([#11](https://github.com/oxc-project/oxc-htmlish-parser/pull/11))

## [0.0.1](https://github.com/oxc-project/oxc-htmlish-parser/compare/oxc-htmlish-parser-v0.0.0...oxc-htmlish-parser-v0.0.1) - 2026-10-30

### Other

- consolidate docs into AGENTS.md ([#10](https://github.com/oxc-project/oxc-htmlish-parser/pull/10))
- release v0.0.0 ([#7](https://github.com/oxc-project/oxc-htmlish-parser/pull/7))

## [0.0.0](https://github.com/oxc-project/oxc-htmlish-parser/releases/tag/oxc-htmlish-parser-v0.0.0) - 2026-10-29

### Added

- *(parser)* add ParserOptions::template_placeholder for template placeholders in tag names ([#4](https://github.com/oxc-project/oxc-htmlish-parser/pull/4))
- *(parser)* parse end tags of omitted html, head and body ([#3](https://github.com/oxc-project/oxc-htmlish-parser/pull/3))
- parse Angular control flow blocks
- add differential fuzz against angular-html-parser and vue
- initial htmlish parser with html and vue dialects

### Fixed

- read Angular block names with Angular's whitespace
- read Vue and Angular templates as their compilers do
- self-close on `/>` after an unquoted value in Angular
- follow WHATWG's optional end tags in HTML, `--!>` and script escapes everywhere
- report quotes in attribute names, read `</` without a name as a bogus comment everywhere
- read names, end tags and Angular interpolations as decided against the fuzz findings
- read raw text ends, empty comments and CDATA as the HTML tokenizer does

### Other

- *(parser)* pass self-closing elements in one step when closing implicitly ([#5](https://github.com/oxc-project/oxc-htmlish-parser/pull/5))
- *(parser)* keep the scanning helpers inlined past the dialect checks ([#2](https://github.com/oxc-project/oxc-htmlish-parser/pull/2))
- point README at AGENTS.md, and match what is not parsed yet
- close what a second fresh reader still had to guess
- settle what a fresh reader of the decision procedure had to guess
- hold DIVERGENCES.md to its fixtures and quirks, and probe every reader
- name each divergence by its concern and lead with what we do
- cosmetic changes
- differential fuzz by dialect table, with mutations, files and invariant checks
- split the builder by construct and keep parser parts under `parser/`
- split Angular blocks into their own module and name dialect switches
- record element name prefixes as part of the name
- [**breaking**] store the AST as one node list linked by NodeId
- look up the tag table once per element
