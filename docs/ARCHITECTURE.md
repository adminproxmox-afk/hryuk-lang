# Architecture

`Lexer` turns UTF-8 source into located tokens. `Parser` consumes those tokens and creates the AST in `parser.rs`. `Interpreter` evaluates AST nodes against parent-linked environments. `Value` is an enum; functions close over their declaration environment. The binary contains only CLI and REPL wiring.

The implementation intentionally uses only the Rust standard library. File access is limited to explicit CLI paths; system time and stdin are exposed only through documented built-ins. The interpreter resets its 5,000,000-instruction budget for each `interpret` call, including each REPL entry.

The interpreter keeps a weak registry of environments. At the end of each execution it traces from globals through closures and arrays, then clears unreachable environment cycles. This preserves escaping closures and REPL globals while reclaiming local recursive-function cycles. Dropping the interpreter clears all registered scopes so global recursion cycles are released too. Collection runs at execution boundaries rather than during an active call.

`Compiler` lowers the existing AST to a constant pool and located instruction streams. Functions are separate code objects; a closure instruction pairs a function index with the current parent-linked environment, so nested functions can capture and mutate enclosing variables. `Vm` executes the same dynamic values and built-ins with a 5,000,000-instruction limit and a 512-call limit. The bytecode reader checks format header, bounds, UTF-8, opcode tags, constant/function references, and jump destinations before the VM runs the file.

AST expressions and statements carry source spans; loaded module statements also retain their source path. Bytecode instructions retain line/column, half-open UTF-8 byte offsets, and an optional source path. Interpreter and VM errors can therefore show the right module snippet when that source file is still available on disk; the bytecode stores its path, not a copy of the source text. The VM and interpreter remain separate execution backends; parity tests cover the implemented vertical slice.
