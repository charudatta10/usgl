# USGL — Universal Systems & Glue Language

A from-scratch implementation of the USGL language described in
[`rfc.md`](rfc.md). This repository is **Phase 3**: a dependency-free
interpreter written in Rust with static type checking, a bytecode compiler and
stack VM, a `us` command-line interface, CI-tested and cross-released for
Linux, macOS, Windows, Android, iOS, and the web (WASM).

> No external crates. Only the standard library is used.

[![CI](https://github.com/chaito10/usgl/actions/workflows/ci.yml/badge.svg)](https://github.com/chaito10/usgl/actions/workflows/ci.yml)
[![Release](https://github.com/chaito10/usgl/actions/workflows/release.yml/badge.svg)](https://github.com/chaito10/usgl/actions/workflows/release.yml)

```
┌──────────────┐   lexer    ┌─────────┐   parser   ┌──────┐   ┌──────────┐
│  .us source  │ ────────►  │ Tokens  │ ────────►  │ AST  │ ─►│ bytecode │
└──────────────┘            └─────────┘            └──────┘   └────┬─────┘
                                    │                           │  VM
                                    └──────── eval ─────────────┴──► Values
```

The tree-walking interpreter stays the reference implementation; the bytecode
VM is a second engine that has to match it byte for byte.

## Build & test

```sh
cargo build            # builds target/debug/us.exe
cargo test             # 78 integration tests (lib API, CLI, tree/VM parity)
```

## Documentation

Full reference documentation lives in [`docs/`](docs/README.md):

| Document | Contents |
| --- | --- |
| [Getting started](docs/getting-started.md) | Install, first program, the two engines |
| [Language reference](docs/language-reference.md) | Syntax, types, control flow, functions, modules |
| [Standard library](docs/stdlib-reference.md) | Every builtin, plus known gaps |
| [Type checker](docs/type-checker.md) | What is checked and what is not |
| [CLI reference](docs/cli-reference.md) | Every `us` subcommand, exit codes, REPL |
| [Bytecode VM](docs/vm.md) | Compiler, opcode set, module linking, parity rules |
| [Architecture](docs/architecture.md) | Source layout, design invariants, phase plan |

## Usage

```sh
us examples/smoke.us          # run a script
us run examples/tests.us      # run a script (same as above)
us run --vm examples/smoke.us # run a script on the bytecode VM
us compile examples/smoke.us  # compile to bytecode and disassemble
us repl                       # interactive REPL
us test [FILE]                # run `test "name" { ... }` blocks (.us in cwd if omitted)
us test --vm [FILE]           # run `test` blocks on the bytecode VM
us check FILE                 # syntax-check only
us fmt FILE                   # pretty-print to stdout
us fmt -w FILE                # rewrite the file in place
us version
us help
```

Exit code is `0` on success; a failed assertion or an unhandled error exits
non-zero.

## Bytecode VM

Phase 3 adds a stack-based bytecode compiler (`src/compile.rs`) and VM
(`src/vm.rs`). Both engines share the same `Env` for globals, so builtins,
script-level `var`s, and closures passed into `map`/`filter` behave the same
either way. Imported `.us` files are compiled too, including nested imports
and cross-module calls.

`us compile` prints the disassembly:

```
$ us compile hello.us          # hello.us: println("hi")
== <script> ==
   0  get_global    println
   1  push_const    hi
   2  call          argc=1 [_]
   3  pop
```

`us run --vm` and `us test --vm` select the VM; without those flags the
tree walker runs. Every snippet in the test suite is asserted to produce
identical output, exit code, and error messages on both engines, so semantics
cannot drift between them silently.

## What works today (Phase 3)

| Area | Status | Notes |
| --- | --- | --- |
| `let` / `var` / `const` | yes | immutability is checked at type-check time |
| Numbers, strings, chars, bools, nil | yes | `i64` ints, `f64` floats |
| Arrays & maps | yes | `.sort`, `.keys`, `.values`, `.len`, indexing, `[]` literal |
| Structs | yes | field access, struct literals, unknown-field rejection |
| Enums | yes | `Status.Failed(x)` constructors, `match` with bindings + `_`, variant validation |
| `fn`, return type arrow | yes | recursion, closures, arrow bodies `fn(x) => x * 2` |
| Higher-order: `map` / `filter` | yes | global (pipeline-friendly) |
| Pipelines `a \|> f(x)` | yes | rewritten at parse time into `f(a, x)` |
| `if` / `else if` / `else` | yes | both as statements and expressions (`let y = if ...`) |
| `while`, `for .. in ..`, `loop` | yes | `break` / `continue` |
| `?` error propagation | yes | unwraps `Result` (type-checked), else aborts with the error |
| Option / Result | yes | `Some` / `None` / `Ok` / `Err`, `.unwrap`, `.is_ok`, `.ok` |
| String methods | yes | `trim`, `upper`, `lower`, `split`, `replace`, `contains`, `length` … |
| JSON module | yes | `json.parse` (static `Result`) + `json.stringify` (compact / `pretty=true`) |
| fs module | yes | `read`, `write`, `append`, `exists`, `list`, `directories`, `glob`, `mkdir`, `remove` |
| process module | yes | `process.run`, captured stdout/stderr/status |
| os / time / math / Bytes / Buffer | partial | `os.args`, `time.now`, `math.*` unhappy when mixed types |
| `import` | yes | relative `.us` files resolved from the importing file's directory; dotted paths (`import geo.area`) reach nested files |
| `test "name" { }` blocks | yes | `us test` runs them and reports pass/fail |
| Bytecode compiler + VM | yes | `us run --vm`, `us compile`, `us test --vm`; matches the tree walker |
| REPL | yes | multi-line input, `:clear`, `:reset`, prints `=> value` |
| `us fmt` | yes | canonical formatting; idempotent |
| Type checking | yes | `us check`; hard gate for `us run` / `us test`. Resolves imports, so module calls are checked against their declared signatures |
| Concurrency / channels / async | no | parsed/awaited as placeholders where possible |
| FFI / extern | no | reserved |

## Pipeline details

`let names = users |> map(fn(u) => u.name)` is accepted and desugared at parse
time to `map(users, fn(u) => u.name)`, which the formatter will print back.
Source `|>` is the canonical spelling and round-trips through `us fmt`.

## `test` blocks

Intended for trailing assertion suites in a script:

```usgl
test "fibonacci" {
    assert_eq(fib(10), 55)
}
```

`us test` runs every `test` block in an isolated scope, reporting
`ok`/`FAIL` per suite. `assert_eq` aborts the suite on mismatch. `us test --vm`
runs the same blocks on the bytecode VM and reports identically.

## Project layout

```
.github/workflows/
  ci.yml        fmt check + tests (ubuntu/windows/macos) + wasm smoke
  release.yml   13-target cross-build matrix + GitHub release
src/
  lexer.rs     tokenization (newline-significant)
  parser.rs    recursive-descent → AST
  ast.rs       AST + typed params/fields/variants
  check.rs     static type checker
  eval.rs      tree-walking interpreter, closures, control flow
  bytecode.rs  Op set, Chunk, CompiledFn
  compile.rs   AST → bytecode (jumps, closures, match patterns)
  vm.rs        stack VM; shares Env/builtins with the tree walker
  value.rs     Value, Function, TypeInfo, ordering, equality
  env.rs       scope chain (modules are envs too)
  builtins*.rs stdlib modules (json, fs, time, os, process, math, strings)
  fmt.rs       canonical formatter
  repl.rs      interactive loop
  token.rs     token kinds + spans
  error.rs     TargetResult<_, UsglError> spans
  main.rs      `us` CLI
tests/usgl.rs  integration tests (lib API + tree-walker/VM parity)
tests/modules.rs module import/linking parity
tests/cli.rs    end-to-end CLI tests (both engines)
examples/     runnable scripts + test suites
www/          in-browser WASI demo (runs the real us.wasm)
docs/         reference documentation
```

## CI / release matrix

`.github/workflows/ci.yml` runs on every push/PR: `cargo fmt --check`, a release
test suite on ubuntu/windows/macos, and a WASI build smoked under `wasmtime` on
both the interpreter and the bytecode VM.

`.github/workflows/release.yml` builds every target below and publishes them to a
GitHub Release when a `v*` tag is pushed (or on `workflow_dispatch`):

| Platform | Targets (arch) | Built with |
| --- | --- | --- |
| Linux | x86_64, i686, aarch64, arm, armv7, riscv64 | `cross` (GNU) |
| Windows | x86_64, i686, aarch64 | `cargo-xwin` (MSVC `.exe`) |
| macOS | x86_64, aarch64, **universal2** | native macOS runner + `lipo` |
| Android | armv7 (armeabi-v7a) | `cross` (NDK image) |
| iOS | aarch64 (device), x86_64 + arm64 (sim) | native macOS runner |
| Web | `us.wasm` (WASI), `us-bare.wasm` | `cargo build --target wasm32-*` |

The release job also attaches `SHA256SUMS.txt` and the `www/` browser bundle.

## Running in a browser

The `www/` demo loads `us.wasm` (the WASI build) and runs it with
`@wasmer/wasi` — same binary as the CLI. After a release it is served from the
release assets; locally you can reproduce it with:

```sh
cargo build --release --target wasm32-wasip1
cp target/wasm32-wasip1/release/us.wasm www/us.wasm
python -m http.server 8000 --directory www   # open http://localhost:8000
```

Or run the wasm headlessly:

```sh
bash$ wasmtime run us.wasm my_script.us
```

## Remaining roadmap

Marks/threads, FFI/extern wiring, and a project-level linker for multi-file
builds. The bytecode VM already compiles multi-file programs by following
`import` at run time.