# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/).

## [Unreleased]

### Changed
- RFC revision 0.2. §69 is now the single canonical phase definition; the three
  conflicting phase schemes (§35, §69, repository numbering) are reconciled,
  and the repository's bytecode-VM step is registered as Phase 3. Added per-phase
  completion criteria, `us build` vs `us run` semantics and `us.lock` (§16),
  concrete behaviour for every reserved CLI command (§33), `extern` binding
  rules (§30), a JavaScript marshalling ABI table (§27), and normative
  `os.exit(n)` semantics (§32).

## [0.3.0] - 2026-09-29

### Added
- Phase 3 bytecode compiler and stack VM (`src/bytecode.rs`, `src/compile.rs`,
  `src/vm.rs`): a register-free stack machine with upvalue closures, jump
  patching for `if`/`while`/`for`/`loop`, `?` unwrapping, pattern matching, and
  a disassembler.
- `us run --vm <file.us>` runs a program on the VM; `us compile <file.us>`
  compiles to bytecode and prints the disassembly.
- `us test --vm [files...]` runs `test` blocks on the VM. Both engines report
  identical pass/fail lines, counts and exit codes.
- `compile_source`, `disassemble_source`, `run_source_bytecode` and
  `run_source_bytecode_with_output` lib APIs.
- Imported `.us` files are compiled and executed by the VM, including nested
  imports, module-level constants, and cross-module function calls.
- The type checker resolves `import`ed files, so calls into a module are checked
  against the signatures it declares. Dotted paths (`import geo.area`) resolve to
  nested files, and a module's own imports are not visible to its importer.
- 53 tree-walker/VM parity tests plus 14 module tests, so the bytecode VM and
  the reference interpreter cannot diverge silently.
- 11 end-to-end CLI tests covering both engines.
- `docs/`: getting started, language reference, standard library reference, type
  checker, CLI reference, bytecode VM, and architecture.

### Changed
- Globals are now a single shared `Env` for both engines: compiled code sees
  builtins, mutates script globals, and hands closures to `map`/`filter` that
  the tree walker can call. Module files are a child scope of the global
  environment, so they see builtins and script globals without leaking their
  own bindings back to the importer.
- Loop compilation fixed for `continue` in `for` bodies (it now reaches the
  increment) and for a failing `while`/`for` condition (which no longer leaks
  stack slots).

### Fixed
- A compiled function's return value no longer leaks into the caller when the
  script chunk ends, so detached calls (a `map` builtin receiving a compiled
  closure) return the right value.
- Unknown globals and immutable-assignment errors report the same message on
  both engines.
- An unknown member of a builtin module now reports one error instead of two.
- `os.exit(n)` now exits with code `n` instead of always failing with code `1`
  and printing a spurious `exit(n)` message.

## [0.2.0-rc.2] - 2026-09-25

### Added
- Phase 2 static type checker (`src/check.rs`): scoped binding analysis with
  mutability tracking, function/builtin/method signatures, struct and enum
  validation, `?`-unwrapping rules, `for` iterable inference, arity checks.
- `us check` now runs the type checker (multi-error output, exit 1).
- `us run` and `us test` hard-gate on a clean type-check before executing.
- `typecheck_source` / `check_source` lib APIs; integration tests for the
  checker (28 tests total).
- Android release builds trimmed to `armv7-linux-androideabi`; README matrix
  now "13-target".

## [0.1.0] - 2026-09-25

### Added
- Phase 1 interpreter MVP: lexer, parser, AST, tree-walking evaluator, REPL,
  canonical formatter, `test` blocks, CLI (`us run/repl/test/check/fmt`).
- Standard library: json, fs, time, os, process, math, strings, Buffer, Bytes.
- Global `map` / `filter`, pipelines, `if`-expressions, Option/Result with `?`.
- CI (`ci.yml`) and 13-target cross-platform release matrix (`release.yml`)
  covering Linux, Windows, macOS, iOS, Android, and WASM (WASI + bare).
- In-browser WASI demo under `www/`.