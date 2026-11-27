# HRYUK bytecode format

`.hbc` is a versioned little-endian format. Version 2 has a 16-byte header:

| Field | Size | Value |
| --- | ---: | --- |
| Magic | 4 | ASCII `HRYK` |
| Format version | 2 | `2` |
| Flags | 2 | `0` (other values are rejected) |
| Payload length | 8 | Number of following bytes |

The payload stores the main function index, constant table, and function table. Constants are null, booleans, f64 numbers, or length-prefixed UTF-8 strings. Each function stores its UTF-8 name, parameter names, and instructions. Every instruction is followed by its source line, column, and half-open UTF-8 byte range (`start..end`) in the original source. Integer counts and indexes use u32; jump targets are absolute instruction indexes within the current function.

The loader rejects oversized or truncated payloads, invalid magic/version/flags, invalid UTF-8, unknown constant or instruction tags, out-of-range constant and function references, invalid jumps, inconsistent reachable stack/scope/handler flow, and trailing bytes. It returns an error before execution. The format uses inline typed constant records in a deduplicated constant table; it is not a native executable and is not guaranteed compatible across future format versions.

Inspect a file with `hryuk disasm program.hbc`.
