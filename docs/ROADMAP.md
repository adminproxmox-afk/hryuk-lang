# Roadmap

## Audit

- **Working:** Unicode-aware lexer and located tokens; recursive-descent parser and AST; tree-walking interpreter; nested scopes, functions, recursion, arrays, control flow and catchable runtime errors; a compiler to versioned `.hbc` bytecode; a stack VM with closures; name/control-flow analysis; CLI, persistent REPL, examples, standard library, and Windows/Linux/macOS CI.
- **Needs stabilization:** source ranges are available for tokens, statements, expressions, and bytecode instructions; source diagnostics underline the starting column. Columns count Unicode scalar values, not terminal display columns. `Environment` and captured functions use strong `Rc` references; a function stored in its captured environment can form a reference cycle.
- **Not implemented:** project manifests, package manager, GUI Studio, debugger, module imports, and the broader standard library described in the product plan.
- **Current boundaries:** arrays can be mutated through built-ins, not indexed assignment. The CLI and interpreter are one package with no external dependencies; CI already covers three desktop operating systems.

## Stage 1 — Stabilize the interpreter

- [x] Make parser recovery return a diagnostic instead of panicking at the first token.
- [x] Make `Parser::new` safely accept an empty token list or a list without EOF.
- [x] Carry UTF-8 byte ranges alongside line/column positions and render source snippets with a caret in CLI diagnostics.
- [ ] Break function/environment reference cycles without losing escaping closures or recursion; add a regression test for captured local variables and recursion.
- [ ] Add boundary tests for Unicode positions, nested calls, array indexing, and execution limits.
- [ ] Keep the existing interpreter and syntax behavior as compatibility fixtures.

Implementation touch points: `src/token.rs` and `src/lexer.rs` for source positions; `src/parser.rs` to carry spans into AST nodes; `src/runtime/mod.rs` for environment ownership and error locations; `src/main.rs` for diagnostic rendering; `tests/pipeline.rs` for cross-component behavior. Avoid a broad rewrite until these changes are characterized by tests.

## Cargo structure and dependencies

Keep the current single package for the interpreter and CLI: it already exposes a reusable library (`src/lib.rs`) and binary, and splitting it now would add moves without a second consumer. No dependency is needed for the first stabilization work. When Studio is implemented, introduce a workspace with `crates/hryuk-core` (lexer/parser/runtime API), `crates/hryuk-cli`, and `studio`; keep GUI dependencies inside `studio`. Add only the selected GUI framework and focused libraries that the implementation actually uses.

## Later stages

- [ ] CLI 1.0: project commands and integration coverage over the shared library; `run`, `check`, `compile`, and `disasm` exist.
- [ ] Standard library: expand documented string, array, filesystem, and system operations.
- [x] Compiler and VM vertical slice: expressions, variables, branches, loops, functions, recursion, closures, arrays, built-ins, `.hbc`, disassembler, and interpreter parity for covered cases.
- [x] Compiler exceptions and name/control-flow analysis: `ПОПЫТКА`/`СПАСАЙСЯ`, nested call propagation, unknown names, and invalid return/loop control.
- [ ] Compiler and VM completion: verify unreachable bytecode sequences, broaden cross-platform CLI tests, and improve diagnostics for persisted bytecode.
- [ ] Projects and modules: manifest, multi-file builds, relative imports, and repeat-load protection.
- [ ] HRYUK Studio: editor, file panel, console, diagnostics, run and compile actions backed by the core API.
- [ ] Debugger, local package management, application packaging, installation, and release quality.
