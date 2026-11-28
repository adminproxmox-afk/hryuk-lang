# Roadmap

## Audit

- **Working:** Unicode-aware lexer and located tokens; recursive-descent parser and AST; tree-walking interpreter; nested scopes, functions, recursion, arrays, `ПОКА`, counted `ДЛЯ`, and `ДЛЯ КАЖДОГО` loops, control flow and catchable runtime errors; a compiler to versioned `.hbc` bytecode; a stack VM with closures; name/control-flow analysis; CLI, persistent REPL, examples, standard library, and Windows/Linux/macOS CI.
- **Needs stabilization:** source ranges and paths flow through module AST, bytecode, and runtime diagnostics; columns count Unicode scalar values, not terminal display columns. Environment cycle collection runs at interpreter execution boundaries, not during a long-running call.
- **In progress:** HRYUK Studio native desktop editor; project panel, tabs, syntax colors, line numbers, search/replace, save, check, run, interactive input/output, cancellation, and `.hbc` build/run are implemented. See `docs/STUDIO.md` for gaps.
- **Not implemented:** project dependencies, package manager, debugger, app packaging/installers, and parts of the broader standard library described in the product plan.
- **Current boundaries:** arrays support indexed assignment; deeply nested lvalue paths and string-index assignment are not supported. CLI and core stay in one package; GUI dependencies live in the `studio` workspace member. CI covers three desktop operating systems.

## Stage 1 — Stabilize the interpreter

- [x] Make parser recovery return a diagnostic instead of panicking at the first token.
- [x] Make `Parser::new` safely accept an empty token list or a list without EOF.
- [x] Carry UTF-8 byte ranges alongside line/column positions and render source snippets with a caret in CLI diagnostics.
- [x] Break unreachable function/environment reference cycles without losing escaping closures or recursion; test execution-boundary collection and interpreter teardown.
- [ ] Add boundary tests for Unicode positions, nested calls, array indexing, and execution limits.
- [ ] Keep the existing interpreter and syntax behavior as compatibility fixtures.

Implementation touch points: `src/token.rs` and `src/lexer.rs` for source positions; `src/parser.rs` to carry spans into AST nodes; `src/runtime/mod.rs` for environment ownership and error locations; `src/main.rs` for diagnostic rendering; `tests/pipeline.rs` for cross-component behavior. Avoid a broad rewrite until these changes are characterized by tests.

## Cargo structure and dependencies

Keep the current single package for the interpreter and CLI: it already exposes a reusable library (`src/lib.rs`) and binary, and splitting it now would add moves without a second consumer. No dependency is needed for the first stabilization work. When Studio is implemented, introduce a workspace with `crates/hryuk-core` (lexer/parser/runtime API), `crates/hryuk-cli`, and `studio`; keep GUI dependencies inside `studio`. Add only the selected GUI framework and focused libraries that the implementation actually uses.

## Later stages

- [ ] CLI 1.0: richer project commands, source-aware build diagnostics, and integration coverage over the shared library. `init`, `build`, project-directory `run`, `check`, `compile`, and `disasm` exist.
- [x] Standard library baseline: shared builtin-name catalog; documented contracts for all functions; numeric, Unicode string, array mutation, input/time, and UTF-8 file operations match in interpreter and VM.
- [ ] Additional libraries: add directory/path APIs, richer date/time operations, and process/system integration only when portable contracts and concrete language use cases are defined.
- [x] Add counted `ДЛЯ ... ОТ ... ДО ...` loops with single-evaluation bounds and `ПРЕРВИ`/`ПРОДОЛЖАЙ` parity across interpreter and VM.
- [x] Add `ДЛЯ КАЖДОГО` array iteration with single evaluation, fixed initial length, and interpreter/VM behavior parity.
- [x] Compiler and VM vertical slice: expressions, variables, branches, loops, functions, recursion, closures, arrays, built-ins, `.hbc`, disassembler, and interpreter parity for covered cases.
- [x] Compiler exceptions and name/control-flow analysis: `ПОПЫТКА`/`СПАСАЙСЯ`, nested call propagation, unknown names, and invalid return/loop control.
- [ ] Compiler and VM completion: validate scope/handler flow in unreachable blocks and continue cross-platform CLI edge coverage; stack underflow and stack-height joins are checked for unreachable instructions, and source paths are retained in HBC v4 for persisted bytecode diagnostics.
- [ ] Projects and modules: single-entry manifest, relative source imports, cycle protection, and duplicate-load protection exist; implement dependency metadata, richer multi-file semantics, and installed package resolution.
- [ ] HRYUK Studio: working native editor and core actions exist; unsaved-change prompts and output history are implemented. Finish editor navigation polish, broader file operations, and release packaging.
- [ ] Debugger, local package management, application packaging, installation, and release quality.
