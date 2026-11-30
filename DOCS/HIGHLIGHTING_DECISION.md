# Syntax highlighting: keep syntect

Pinel uses syntect for syntax highlighting. Tree-sitter is deferred, and its
unused dependencies are removed. This resolves the decision in #200; a
migration needs its own measured implementation proposal.

## Why

The active canvas editor uses syntect's default grammars, parses sequentially,
and caches highlight state between lines. Edits invalidate the affected suffix
of that cache. See [the editor cache](../crates/iced-code-editor/src/canvas_editor/caches.rs)
and [text rendering](../crates/iced-code-editor/src/canvas_editor/render/text.rs).

Pinel maps TextMate scopes to a small, documented set of syntax tokens in
[theme.rs](../src/theme.rs). The token inspector and TextMate colour importer
use the same model. Keeping this path preserves existing theme behaviour and
language coverage while the customization APIs settle.

Tree-sitter could distinguish definitions, calls, parameters and other syntax
roles more precisely. Adding the crates alone does not supply that behaviour:
it also needs grammar selection, capture queries, incremental edit tracking,
cache invalidation, and a capture-to-token mapping. None of those paths is
implemented in Pinel today. Carrying unused grammars adds dependencies without
improving highlighting.

## When to revisit

A proposal should include a concrete example that syntect cannot colour as
intended, plus a prototype integrated into the canvas editor. Evaluate:

- Correct captures for incomplete code, multiline strings and comments, Unicode,
  edits, undo and redo.
- Parse latency and memory for initial load, typing, and edits near the start of
  large files, compared with the existing cached path.
- A stable mapping to `syntax.*` tokens, with an explicit policy for any new
  tokens and compatibility with existing themes and the inspector.
- Language coverage, grammar/query maintenance, and a working syntect fallback
  for languages without a tree-sitter grammar.
- Packaging, supported Rust toolchain, and dependency cost.

Until that work demonstrates a useful improvement, syntect remains the single
highlighting engine. This decision does not remove LSP completion, navigation
or diagnostics; those use separate paths.
