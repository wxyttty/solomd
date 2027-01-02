# SoloMD

A single-file Markdown editor written in Rust. Open a `.md` file and start writing; no vault or folder setup. It adds five AI writing actions to the usual Typora-style workflow: rewrite, continue, translate, format, and polish.

## What works

- **Single-file launch**: `solomd note.md` opens the file directly. Open, Save As, and recent files are available in the app. The start page shows recent files; opening a named document collapses the sidebar, and the “Outline” and “Recents” buttons in the title bar open their own panels.
- **WYSIWYG editing**: headings, paragraphs, emphasis, strike, inline code, links, quotes, ordered/unordered/task lists, code blocks, tables, images, and horizontal rules. A format toolbar exposes headings, bold, italic, strike, inline code, lists, quotes, code blocks, tables, images and rules.
- **Source mode**: `⌘/` switches between the rich document and raw Markdown. Front matter and line endings survive the round trip. The source editor has line numbers, active-line highlight, indent guides and folding (front matter, heading levels, fenced code blocks, callouts); `⇧⌘D` puts the source and a read-only preview side by side.
- **Images**: `file://` local paths work (including percent-encoded names); paste or drop an image; it is copied into `assets/` beside the document, rendered from an absolute path while editing, and written back as a relative path on save.
- **Code, diagrams, and math**: syntax highlighting per language; a ` ```mermaid ` fence renders as SVG in the rich view; `[toc]` becomes a clickable outline; `$...$`, `$$...$$` and pasted `\(...\)` / `\[...\]` render through RaTeX, and unchanged formulas keep their original delimiters on save. Source mode edits fences and TeX source. HTML export and rich-text copy render formulas as offline MathML; PDF goes through typst and Word through the converter (OMML).
- **Typography**: a read-only reading mode (`⌘⇧Y` or the “Read” toolbar button), a `/` slash menu in an empty paragraph for headings/lists/quotes/code/tables/TOC (typing filters it), rich-text copy (selection to HTML clipboard), and a selection bubble for bold/italic/strike/inline code, rich-text copy and AI writing; a 2px reading-progress line across the top of the editor; centered reading column, selectable font size and line height, light/dark/system appearance, focus mode that dims every block except the one being edited (`⌘⇧F` or the “Focus” toolbar button), typewriter mode that keeps the caret line around 42% from the top (`⌘⇧T` or the “Typewriter” button), and six palettes (Cobalt default, Warm Paper, Graphite, Celadon, Rosé Pine, Nord) with light and dark variants; rich-text headings and GitHub Callouts fold and unfold with the arrow button or `⌥⌘F`.
- **Editing assistance**: Enter continues lists and Tab / Shift-Tab nest them; rich text auto-pairs `()`, `[]`, `{}` and skips over a closing bracket; source mode auto-pairs brackets, quotes and backticks; Markdown markers support `**bold**`, `*italic*`, `~~strike~~`, inline code and `==highlight==` input rules; `⌥⌘L` formats the document and `⌥⌘C` copies the selection as Markdown.
- **Export and print**: standalone themed HTML with local images embedded as data URIs, PDF, Word (docx), ePub, and Typst (`.typ`); the converter is `weavon` when present and `pandoc` otherwise. PDF has three layout templates (Reading / Print / Manuscript, switched from File → PDF layout template) that share A4, Songti body text, Menlo code and syntax highlighting; Print Preview uses the same template.
- **Tabs**: several documents share one window; opening a file, `⌘T`, or the tab bar `+` adds a tab. Closing a tab saves documents that have a path. Each tab keeps its own undo history, scroll position and source mode; reopening the active file does not add a duplicate tab. Named tabs and the active tab are restored on the next launch; launching with a file argument opens only that file.
- **Themes**: Cobalt (default), Warm Paper, Graphite, Celadon, Rosé Pine and Nord are built in; the View menu can import an NSH theme JSON.
- **Insert and tables**: the Insert menu adds images, a 3×3 table, or a TOC; clicking a table’s row or column handle opens the built-in menu to add/delete rows and columns, move rows up/down or columns left/right, merge/split cells, toggle the header row, or delete the table. Tables fill the reading column, wrap wide cells, resize rows/columns by dragging borders, and keep the header row sticky while scrolling.
- **Footnotes**: `[^id]` and `[^id]: text` become a reference and a definition at the end; pressing the reference jumps to it, and saving restores Markdown.
- **Code and images**: a code block shows its language and a copy button; pressing an image opens an in-app lightbox closed with Esc or “Close”.
- **Find and jump**: `⌘F` find and replace (case toggle, regex, whole word, selection scope, previous/next, replace all, with match highlighting and an inline invalid-regex notice); `⇧⌘/` shortcut reference; `⌘P` filters recent files; `⌘⇧1` opens the outline (hover a truncated heading for the full title) and `⌘⇧2` opens recent files. Outline, TOC and find jumps record navigation history; `⌥←` / `⌥→`, the View menu and the command palette go back and forward across tabs and source/rich modes.
- **File safety**: checks disk mtime every 2 seconds. A clean document reloads when another tool changes it; unsaved edits get a notice and pause autosave. Saving checks the disk version first and refuses to overwrite a conflicting file; File → Reload discards local edits after confirmation.
- **CJK detail**: Edit → Fix CJK emphasis rewrites `**（重点）**`, which CommonMark refuses, to `（**重点**）`.
- **Format fidelity**: front matter, line endings, relative image paths, reference-link definitions, HTML comments/blocks and GitHub Callout `[!TYPE]` markers are written back as they were; callout quotes get a type-tinted background; bullet markers, emphasis delimiters and heading style are normalized. Non-UTF-8 files (such as GBK) are decoded with the detected encoding and saved back in it; the encoding can also be switched from the File menu or settings.
- **Status bar**: cursor line/column, line ending (LF / CRLF), save encoding (UTF-8 / GBK), words, characters, lines, and reading time.
- **Command palette and settings**: `⇧⌘P` opens the command palette to filter and run menu, view, export and AI actions by Chinese or English keywords; `⌘,` opens the searchable settings overlay for appearance, palette, reading width, font size, line height, line ending, encoding, focus, typewriter and the PDF layout template.
- **Math and diagram interaction**: pressing a block formula opens an editor popup with live typesetting preview and writes the TeX back on save; pressing a Mermaid diagram opens a zoomable viewer overlay (50%–300%, reset and close).
- **AI writing**: select text and use the floating “AI writing” button, the AI menu, or the “Actions” menu in the AI panel for rewrite, continue, translate, format or polish. Continue uses the text before the cursor as context. The result is shown in place as an “Original / AI suggestion” review block with a split word-level diff; Accept replaces the original and Reject undoes the insertion to restore the original formatting. The document is read-only while the review is open, and AI generation or review blocks tab switching, closing and reloading. Only OpenAI-compatible endpoints are supported; API keys live in the local `settings.json` with mode 0600, never in logs and never in the system keychain. AI settings are a separate window and never block opening the AI panel.

## What this is not

- No knowledge base, RAG, chat panel, tool calls, agents, or recipes.
- No MCP server, Git/WebDAV sync, version history, whiteboard, backlinks, tags, or multiple vaults.
- No plugin marketplace, theme marketplace, or collaboration.

## Build

Rust 1.97 or newer. NSH is pinned to **0.12.0 stable**; nightly is not used.

```sh
cd nsh
cargo run -- ../README.md
```

Checks and tests:

```sh
cd nsh
cargo check
cargo test
cargo build
```

`nsh/` is a Rust app on NSH 0.12.0. `cargo run` starts the macOS backend during development. The `nsh` CLI must be 0.11 or newer (`nsh upgrade`); `nsh check` and `nsh build` are verified. PDF/Word/ePub/Typst export needs `weavon` or `pandoc` (`brew install weavon`), and PDF also needs `typst` (`brew install typst`); without them only the export action fails, editing is unaffected.

```sh
nsh package --target macos
```

## Use

1. Run `solomd`, or `solomd path/to/note.md`.
2. Type. `⌘S` saves, `⌘O` opens, `⌘N` creates a document.
3. Select text and press the floating “AI writing” button.
4. Before the first AI request, open AI settings from the AI panel’s “Settings” button or the AI menu, and fill in provider, base URL, model, and API key.
5. `⌘⇧1` opens the outline and `⌘⇧2` opens recent files; `⌘/` switches source mode.
6. `⌘F` finds and replaces; `⌘P` opens recent files; `⌘T` opens a tab and `⌘W` closes it; the File menu exports HTML/PDF/Word/ePub/Typst.
7. The View menu or the toolbar buttons switch focus mode and typewriter mode; the shortcuts are `⌘⇧F` and `⌘⇧T`.

## Design choices

- **Single file first**: settings, recent files, and state never depend on a folder. There is no vault.
- **Native editor**: both UI and editor are NSH native views. No WebView, no JavaScript runtime.
- **Markdown is the on-disk format**: the rich document exists only while editing. Saving serializes standard Markdown.
- **AI is a writing action, not a chat**: it sees the selection or continuation context, not the whole library.

## Layout

```
nsh/
  src/lib.rs      app shell, title bar, sidebar, status bar, AI overlay
  src/document.rs document model, Markdown/front matter/image paths, atomic save
  src/settings.rs recent files, reading width, appearance, AI connection
  src/ai.rs       OpenAI-compatible streaming client and prompts
  src/highlight.rs syntect code highlighting through RichEditor decorations
  src/fold.rs      source folding ranges (front matter / headings / fences / callouts)
  src/mermaid.rs  Mermaid fence ↔ atom node, SVG rendering through merman
  src/export.rs   HTML export, PDF layout templates, weavon (pandoc fallback)/typst export
  src/code_block.rs code block language label and copy button
  src/image_view.rs image presses and lightbox
  src/toc.rs      `[toc]` outline atom and heading jumps
  src/math_nodes.rs inline/block math nodes and Markdown round-trip
  src/math_render.rs RaTeX layout and canvas drawing
  src/mathml.rs   LaTeX → offline MathML (HTML export and rich-text copy)
  theme.json      warm paper theme (light/dark)
  nsh.json        app metadata, file types, packaging
docs/adr/         architecture decisions
```

## Status

- macOS is verified: compile, unit tests, UI tests, and a real window launch.
- Windows/Linux are kept buildable in direction but are not verified yet.
- The native print dialog is not exposed by NSH, so printing goes through Print Preview; Mermaid and footnotes are edited in source mode; block math can be edited in its popup. HTML export renders math as offline MathML; PDF/Word/ePub/Typst typeset it through weavon or pandoc (Word produces OMML). Each tab keeps its own `Document` and history, so undo/redo, scroll position, source mode and split view survive switching.

## License and credits

MIT. The editor kernel comes from [NSH](https://github.com/longbridge/nsh) `RichEditor`; its ProseMirror/Tiptap ports remain MIT. Interaction choices were informed by Typora, Nomo, ArcMD, markgo, and similar editors.
