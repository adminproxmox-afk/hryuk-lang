# Architecture

`Lexer` turns UTF-8 source into located tokens. `Parser` consumes those tokens and creates the AST in `parser.rs`. `Interpreter` evaluates AST nodes against parent-linked environments. `Value` is an enum; functions close over their declaration environment. The binary contains only CLI and REPL wiring.

The implementation intentionally uses only the Rust standard library. File access is limited to explicit CLI paths; system time and stdin are exposed only through documented built-ins. The interpreter resets its 5,000,000-instruction budget for each `interpret` call, including each REPL entry.
