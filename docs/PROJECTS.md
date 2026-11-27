# Projects

The CLI supports a small single-entry project format. A project contains `hryuk.toml` and an entry source file:

```toml
[package]
name = "hello"
version = "0.1.0"
entry = "src/main.hryk"
```

`name` accepts ASCII letters, digits, `-`, and `_`. `entry` must be a relative path inside the project. The build output is `target/<name>.hbc`; HRYUK packages bytecode and does not claim to produce a native executable.

```sh
hryuk init ./hello
hryuk build ./hello
hryuk run ./hello
```

`run` on a project directory builds the bytecode and executes it with the VM. `build` can also be run without a path from the project root. Project dependencies, module imports, and lockfiles are not implemented yet.

Source files may use `.hryk` (canonical) or `.hry` and import either source extension relative to their own location:

```hryk
ИМПОРТ "lib/math.hryk"
КРИК сложить(20, 22)
```

The shared source loader expands imports once for project builds and direct `run`, `check`, and `compile` commands. It rejects cycles, absolute import paths, unsupported file extensions, and canonical paths that leave the entry directory (or project root during project builds). Imports inside function or control-flow bodies are not supported; imports are top-level declarations.
