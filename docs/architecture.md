# Architecture

## Source layout

```text
src/
  token.rs     token kinds + spans
  lexer.rs     source -> tokens
  ast.rs       AST + typed params/fields/variants
  parser.rs    tokens -> AST
  fmt.rs       canonical formatter
  check.rs     static type checker
  value.rs     Value, Function, TypeInfo, ordering, equality
  env.rs       shared Env / Slot scopes
  eval.rs      tree-walking interpreter (reference engine)
  builtins.rs  global functions, modules, method dispatch
  builtins/    json, time submodules
  bytecode.rs  Op, Chunk, CompiledFn, disassembler
  compile.rs   AST -> bytecode
  vm.rs        stack VM
  error.rs     TargetResult<_, UsglError>, spans
  lib.rs       public API
  repl.rs      interactive loop
  main.rs      the `us` CLI
tests/
  usgl.rs      lib API + tree-walker/VM parity
  modules.rs   module import/linking parity
  cli.rs       end-to-end CLI tests
examples/      runnable scripts + test suites
www/           in-browser WASI demo (runs the real us.wasm)
```

## Pipeline

```text
.us source
   │
   ├─► lexer ──► tokens ──► parser ──► AST ──┬──► eval.rs   ──► Values   (reference)
   │                                          │
   │                                          ├──► compile.rs ──► bytecode ──► vm.rs ──► Values
   │                                          │
   │                                          └──► check.rs  (both engines, before either runs)
   │
   └──► fmt.rs ──► canonical formatting
```

`check.rs` runs before both engines, so a type error prevents execution on
either.

## Design invariants

These are the rules that keep the codebase coherent. Breaking one is a bug, not
a style choice.

### The tree walker is the reference

`src/eval.rs` defines the semantics. The VM is a second implementation that must
agree with it byte for byte — same stdout, same stderr, same exit code, same
error message text.

If they ever disagree, the tree walker wins and the VM is fixed.

### One `Env` for globals

Both engines share a single global environment, so a compiled closure and a
tree-walked closure observe the same variables. This is why `map`/`filter`
callbacks work identically regardless of which engine created them.

Module files get a **child scope** of the global environment: they see builtins
and script globals, and their own bindings stay private.

### No external crates

Only the Rust standard library. This keeps the build fast, the binary small, and
the WASM target trivial to cross-compile.

### Errors are values, spans where possible

`error.rs` provides `TargetResult<T, UsglError>` with source spans. Parse and
type errors carry a file, line, and column. Runtime errors carry a message
chosen to match between engines.

### Fail at the type check when possible

Because `us run` gates on `typecheck_source`, a statically detectable mistake
should be a type error rather than a runtime one. When the checker cannot see
something, the runtime error must be precise.

## Testing strategy

| File | Purpose |
| --- | --- |
| `tests/usgl.rs` | 53 tests: lib API, language features, and tree/VM parity |
| `tests/modules.rs` | 14 tests: module import, linking, and lifetime parity |
| `tests/cli.rs` | 11 tests: end-to-end `us` invocations, both engines |

Parity tests run a snippet on **both** engines and assert the outputs are equal —
including the cases where both *fail*, with the same message. A few use a
`parity_any` helper that only requires the two to agree, for snippets that
exercise error paths.

To add a language feature, add a parity test. If the two engines disagree, the
test tells you which one is wrong.

## Test concurrency

`tests/modules.rs` and the file-based tests in `tests/usgl.rs` each create a
directory under `CARGO_TARGET_TMPDIR`. **Every test must use a unique
directory name** — Cargo runs tests in parallel, and two tests sharing a
directory will race on the same files and produce flaky failures.

## Targets

| Target | Notes |
| --- | --- |
| Linux, macOS, Windows | Native, cross-compiled in `release.yml` |
| iOS, Android | Device builds in the release matrix |
| `wasm32-wasip1` | Runs under `wasmtime`; the primary web target |
| `wasm32-unknown-unknown` | Raw artifact for embedding |
| `www/` | In-browser WASI demo running the real `us.wasm` |

CI (`.github/workflows/ci.yml`) runs `cargo fmt --check`, a release test suite
on ubuntu/windows/macos, and a WASI build smoked under `wasmtime` on **both**
engines.

## Project phases

As of RFC revision 0.2, [`rfc.md`](../rfc.md) §69 is the single canonical phase
definition. The RFC previously carried three inconsistent phase schemes (§35,
§69, and the repository's own numbering); all three are now reconciled into
§69, with the repository's bytecode-VM step registered as an explicit phase
because it is not part of the original six-phase plan.

| Phase | Content | State |
| --- | --- | --- |
| 0 | Specification | in progress |
| 1 | Interpreter MVP — lexer, parser, AST, tree-walking evaluator, REPL, formatter, `test` blocks, CLI, stdlib | done |
| 2 | Static type checker, `us check`, hard gate on `us run` / `us test` | done |
| 3 | Bytecode compiler and stack VM, `us run --vm`, `us compile`, `us test --vm` | done |
| 4 | MIR and native toolchain | next |
| 5 | WASM | partial — WASI targets work; JS bindings and `us build` pending |
| 6 | Embedded profile — `no_std`, `no_heap`, static allocation | not started |
| 7 | Self-hosting — rewriting the compiler in USGL | not started |

Not yet built, in rough dependency order:

- **MIR** — an intermediate representation between the AST and bytecode, which
  is what a native/AOT backend and most optimizations would need
- **Native backend** — real machine code output, distinct from the bytecode VM
- **Project-level linker** — multi-file builds resolved ahead of run time rather
  than by following `import` while executing
- **Marks / threads** — `spawn`, channels, and real `await`
- **FFI / `extern`** — the C ABI the RFC calls mandatory
- **Generics and traits** — `trait` / `impl` currently parse-error
- **JavaScript bindings** — the `us build --target wasm` glue module
- **Self-hosting** — rewriting the compiler in USGL

See [`rfc.md`](../rfc.md) §16, §27, §30, §32, §33, §35, §44, and §69 for the
full design.
