# Virtual machine

HRYUK's VM is stack based. Expressions push values; operators consume their operands and push a result. `Define` consumes a value into the current environment, `Assign` updates the nearest existing binding, and `Print` consumes a value into the VM output. Conditional jumps consume the tested value. Calls consume arguments and a callable, execute a separate function frame, then push the return value.

Environments are parent linked and stored with closures. A function call creates a parameter environment whose parent is the captured environment. This supports recursion, nested functions, and returned closures that mutate captured bindings. Arrays use shared mutable storage and can be passed between functions.

The VM enforces a 5,000,000-instruction budget per run and a maximum call depth of 512. It checks stack underflow, indexes, unresolved names, callable arity, and runtime operation types. Before execution, the bytecode loader validates reachable control-flow paths for stack heights and scope/handler balance at joins. It also checks stack underflow and stack-height joins in unreachable blocks; scope and handler balance are not interpreted for those blocks. Runtime checks remain active.

`TryBegin` records a handler target, the parent environment, and the operand-stack depth. A runtime error unwinds to the nearest handler, restores that state, and binds the error message in the catch environment. Calls propagate errors to the caller frame, allowing a surrounding try block to catch failures from nested functions. Return, break, and continue instructions close handlers and scopes they leave.
