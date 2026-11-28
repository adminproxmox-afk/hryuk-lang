# Compiler

`Compiler::compile` accepts the same parsed `Stmt` tree as the interpreter and returns `Bytecode`. The output has a deduplicated constant pool, a main function, and one code object for each declared function. Each instruction retains the source statement's line and column.

The compiler supports the language statements and expressions after source imports have been expanded: literals, variables and assignment, arrays and indexing (including `name[index] = value`), arithmetic, comparison, short-circuit boolean operations, printing, conditions, all three loop forms, `ПРЕРВИ`, `ПРОДОЛЖАЙ`, functions, recursion, closures, `ВЕРНИ`, `ПОПЫТКА`/`СПАСАЙСЯ`, `АХУЕТЬ`, `ПЕРЕПОЛОХ`, and `НАЧАЛЬНИК`. Indexed assignment targets one named array; nested lvalue paths such as `matrix[0][1] = value` are not part of the grammar. Runtime errors from nested calls are caught by the active handler.

`hryuk check` loads source imports, parses, performs name and control-flow checks, and compiles without executing. The language is dynamically typed, so this is not a static type checker; type and bounds errors can still occur at runtime. `hryuk compile file.hryk` writes `file.hbc`; use `-o` to choose another path. Direct calls to `Compiler::compile` require import-free AST input; use the CLI source loader when compiling modules.

The VM uses the same documented built-in names. Runtime input is read from stdin. The instruction limit and call-depth limit prevent unbounded execution and runaway recursion.
