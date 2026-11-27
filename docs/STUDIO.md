# HRYUK Studio

HRYUK Studio is a native desktop editor built with Rust and `eframe`/`egui`. It depends on the `hryuk` library and uses the same lexer, parser, semantic analyzer, bytecode compiler, bytecode loader, and VM as the CLI.

## Start

From the repository root:

```sh
cargo run -p hryuk-studio -- .
```

Pass a project folder or a `.hryk` source file after `--` to open it directly. With no argument, Studio looks for the nearest workspace `Cargo.toml` above the current directory or executable, then opens the first `.hryk` file it finds.

## Current features

- Native IDE workspace with a compact menu/toolbar, vector-drawn Activity Bar icons, resizable Explorer and lower panel, editor tabs, and a status bar. The sidebar, panel, Zen mode, and full-screen mode can be toggled independently.
- Explorer tree with collapsed folders, selected-file state, type badges, double-click open, context actions, create-file/folder dialogs, rename/delete, copy path, reveal in the OS file manager, refresh, collapse-all, and an option to show hidden files.
- Tabs can be pinned, closed individually, closed in groups, and restored with the active tab when Studio reopens. Switching tabs preserves unsaved edits in their buffers; closing a dirty tab asks what to do.
- The editor uses egui's `TextEdit::code_editor` with an HRYUK lexer-based, cached syntax layout. It supports line numbers, current-line gutter marking, Cyrillic and Latin text, wrapping, horizontal scrolling, per-file cursor/selection/focus/undo state, bracket and quote pairing, and continued indentation. Search selections open at the matched text.
- The in-file search strip is hidden until requested. `Ctrl+F` finds; `Ctrl+H` replaces. Search supports case matching and whole-word matching, next/previous, single replacement, and replace all. Project search results include file, line, and excerpt.
- Command Palette (`Ctrl+Shift+P`) filters and runs implemented file, editor, view, search, run, build, terminal-panel, and settings actions. `Ctrl+P` and `Ctrl+O` open project quick-open.
- Check, run through the VM, compile to a sibling `.hbc` file, and run that bytecode. Execution stays on a worker thread, streams output, accepts `Ввод` data, and can be stopped.
- Lower panel provides Problems, Output, a one-shot project command runner, Debug Console history, and Bytecode. The command runner executes one shell command asynchronously, keeps a 200-command in-memory history, and is not presented as an interactive PTY terminal.
- Dark and light themes, editor font size, tab width, wrapping, line numbers, current-line marking, auto-indentation, pair-closing, hidden-file visibility, and panel dimensions/visibility persist in the user's local application data. The last workspace and open tabs are restored on launch when no explicit file is passed.
- Errors can be opened from Problems or the status bar, which navigates to the reported source position. Runtime/check/build work does not block the GUI.

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+N` | New file dialog |
| `Ctrl+O` / `Ctrl+P` | Quick-open a project file |
| `Ctrl+Shift+O` | Show project-folder controls |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save As |
| `Ctrl+F` / `Ctrl+H` | Find / Find and replace |
| `Ctrl+Shift+F` | Project search |
| `Ctrl+Shift+P` | Command Palette |
| `Ctrl+G` | Go to line |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+B` / `Ctrl+J` | Toggle sidebar / lower panel |
| `Ctrl+`` | Show the project command runner |
| `F5` / `Shift+F5` | Run / stop |
| `Ctrl+W` | Close active tab |

The project panel accepts a folder path; relative paths resolve from the current project root. If no explicit workspace is passed, Studio restores the last workspace when it still exists.

## Boundaries

- Studio currently has no native file picker, split editor, multi-cursor selection, formatter, language-server integration, source debugger, installer, or persistent interactive PTY terminal. The Source Control Activity is an explicit placeholder until Git integration is added.
- Programs with imports run with unsaved editor changes only after saving; this preserves the shared module loader's file-based import resolution.
- Input currently uses the native VM console bridge. The interpreter and CLI keep their existing stdin behavior.
- The editor uses the code-editor mode provided by egui rather than an independent full IDE text engine. It retains the active buffer and layout cache to avoid re-tokenizing on every redraw. A separate editor crate was evaluated; its built-in highlighter/layout would replace the current HRYUK lexer cache without adding virtualized large-file editing, so it was not adopted in this pass.
- Editor indentation and bracket pairing are lightweight editor conveniences; they do not replace formatter, multi-cursor, folding, or completion support.

CI builds and tests the Studio package alongside the language core on Windows, Linux, and macOS. Linux runners install the system X11/Wayland build dependencies used by `eframe`.
