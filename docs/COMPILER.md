# Compiler

`Compiler::compile` accepts the same parsed `Stmt` tree as the interpreter and returns `Bytecode`. The output has a deduplicated constant pool, a main function, and one code object for each declared function. Each instruction retains the source statement's line and column.

The compiler supports literals, variables and assignment, arrays and indexing, arithmetic, comparison, short-circuit boolean operations, printing, conditions, while loops, `ПРЕРВИ`, `ПРОДОЛЖАЙ`, functions, recursion, closures, `ВЕРНИ`, `ПОПЫТКА`/`СПАСАЙСЯ`, `АХУЕТЬ`, `ПЕРЕПОЛОХ`, and `НАЧАЛЬНИК`. Runtime errors from nested calls are caught by the active handler. Arrays are changed through the existing built-ins. The language AST has no indexed-assignment statement.

`hryuk check` parses, performs name and control-flow checks, and compiles without executing. The language is dynamically typed, so this is not a static type checker. `hryuk compile file.hryk` writes `file.hbc`; use `-o` to choose another path.

The VM uses the same documented built-in names. Runtime input is read from stdin. The instruction limit and call-depth limit prevent unbounded execution and runaway recursion.
