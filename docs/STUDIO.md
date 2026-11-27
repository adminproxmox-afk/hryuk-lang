# HRYUK Studio

HRYUK Studio is a native desktop editor built with Rust and `eframe`/`egui`. It depends on the `hryuk` library and uses the same lexer, parser, semantic analyzer, bytecode compiler, bytecode loader, and VM as the CLI.

## Start

From the repository root:

```sh
cargo run -p hryuk-studio -- .
```

Pass a project folder or a `.hryk` source file after `--` to open it directly. With no argument, Studio looks for the nearest workspace `Cargo.toml` above the current directory or executable, then opens the first `.hryk` file it finds.

## Current features

- Native resizable project panel, recursive file list, source tabs, dirty markers, and editor font-size/theme controls.
- HRYUK keyword and literal highlighting, line numbers, search and replace, and standard text selection/copy/paste.
- Open, create, save, rename, and delete files; create folders. Delete asks for confirmation.
- Check, run through the VM, compile to a sibling `.hbc` file, and run that bytecode.
- Runtime work runs on a background thread. Printed lines stream to the output panel; `Ввод` prompts for console input; Stop cancels the active VM loop. The output panel keeps the latest 20 execution results, including errors.
- Switching files or projects while documents have unsaved changes asks whether to save all, discard, or cancel.
- Clicking a diagnostic opens its source file and moves the editor cursor to the reported line and column.

The project panel accepts a folder or file path in its open field. Relative paths resolve from the current project root. New files and folders are created in the project root.

## Boundaries

- Studio currently has no native file chooser, terminal tab, autocomplete, formatter, debugger, or installer.
- Programs with imports run with unsaved editor changes only after saving; this preserves the shared module loader's file-based import resolution.
- Input currently uses the native VM console bridge. The interpreter and CLI keep their existing stdin behavior.
- Editor indentation, bracket pairing, and current-line background are not implemented yet.

CI builds and tests the Studio package alongside the language core on Windows, Linux, and macOS. Linux runners install the system X11/Wayland build dependencies used by `eframe`.
