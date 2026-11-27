# HRYUK Studio

HRYUK Studio is a native desktop editor built with Rust and `eframe`/`egui`. It depends on the `hryuk` library and uses the same lexer, parser, semantic analyzer, bytecode compiler, bytecode loader, and VM as the CLI.

## Start

From the repository root:

```sh
cargo run -p hryuk-studio -- .
```

Pass a project folder or a `.hryk` source file after `--` to open it directly. With no argument, Studio looks for the nearest workspace `Cargo.toml` above the current directory or executable, then opens the first `.hryk` file it finds.

## Current features

- VS Code-inspired native workspace: menu and run toolbar, Activity Bar, resizable Explorer/Search/Modules/Project/Settings sidebar, editor tabs, resizable Problems/Output/Terminal/Debug Console/Bytecode panel, and a status bar. Activity and bottom panels can be hidden from View or their collapse controls.
- Project tree with collapsible folders, file-type glyphs, create/rename/delete context actions, and explicit refresh. Generated `target`, `node_modules`, and `vendor` folders are skipped.
- HRYUK keyword and literal highlighting, a current-line gutter marker, visible-only line-number painting, search/next/previous/replace controls, paired `()`/`[]`/quotes, and continued/nested indentation on Enter.
- Syntax layout is cached until the source, editor width, or font size changes; the editor keeps a stable per-file widget identity so cursor, selection, focus, and undo state survive redraws and tab switches. The editor fills the available workspace height, including for short files.
- Open, create, save, rename, and delete files; create folders. Delete asks for confirmation.
- Check, run through the VM, compile to a sibling `.hbc` file, and run that bytecode.
- Runtime work runs on a background thread. Printed lines stream to the output panel; `Ввод` prompts for console input; Stop cancels the active VM loop. The output panel keeps the latest 20 execution results, including errors.
- Switching files or projects while documents have unsaved changes asks whether to save all, discard, or cancel.
- Clicking a diagnostic opens its source file and moves the editor cursor to the reported line and column.
- Project-wide text search and quick file open (`Ctrl+Shift+F`, `Ctrl+P`), plus a command palette (`Ctrl+Shift+P`) for run/check/build/theme/panel actions.
- Settings retain theme, font size, tab width, and panel dimensions/visibility in the user's local application data folder.
- The Terminal panel executes a command in the project root asynchronously and displays its output and exit code. It is a command runner, not a persistent interactive shell.

The project panel accepts a folder or file path in its open field. Relative paths resolve from the current project root. New files and folders are created in the project root.

## Boundaries

- Studio currently has no native file chooser, language-server autocomplete, formatter, source debugger, or installer.
- Programs with imports run with unsaved editor changes only after saving; this preserves the shared module loader's file-based import resolution.
- Input currently uses the native VM console bridge. The interpreter and CLI keep their existing stdin behavior.
- Editor indentation and bracket pairing are lightweight editor conveniences; they do not replace formatter or completion support.

CI builds and tests the Studio package alongside the language core on Windows, Linux, and macOS. Linux runners install the system X11/Wayland build dependencies used by `eframe`.
