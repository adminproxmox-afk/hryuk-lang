# HRYUK bytecode format

`.hbc` is a versioned little-endian format. Version 4 has a 16-byte header:

| Field | Size | Value |
| --- | ---: | --- |
| Magic | 4 | ASCII `HRYK` |
| Format version | 2 | `4` |
| Flags | 2 | `0` (other values are rejected) |
| Payload length | 8 | Number of following bytes |

The payload stores the main function index, constant table, and function table. Constants are null, booleans, f64 numbers, or length-prefixed UTF-8 strings. Each function stores its UTF-8 name, parameter names, and instructions. Every instruction is followed by its source line, column, half-open UTF-8 byte range (`start..end`), and optional UTF-8 source path. Integer counts and indexes use u32; jump targets are absolute instruction indexes within the current function. `SET_INDEX(name)` consumes an index and a value from the stack and replaces the element in the named mutable array.

The loader rejects oversized or truncated payloads, invalid magic/version/flags, invalid UTF-8, unknown constant or instruction tags, out-of-range constant and function references, invalid jumps, inconsistent reachable stack/scope/handler flow, and trailing bytes. It returns an error before execution. A stored source path is diagnostic metadata: the loader and VM never open or execute that path. Bytecode runtime errors report its path and position; the source CLI can show source snippets for loaded source files. The format uses inline typed constant records in a deduplicated constant table; it is not a native executable and is not guaranteed compatible across future format versions.

Inspect a file with `hryuk disasm program.hbc`.
