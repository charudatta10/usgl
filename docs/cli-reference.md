# CLI reference

The USGL toolchain is a single binary, `us`.

```text
USGL — Universal Systems & Glue Language (interpreter + static type checker)

Usage:
  us <file.us> [args...]      run a program
  us run <file.us> [args...]  run a program (same as above)
  us run --vm <file.us>       run a program on the bytecode VM
  us compile <file.us>        compile to bytecode and disassemble
  us repl                     start the interactive REPL
  us test [files...]          run `test` blocks (default: all *.us in cwd)
  us test --vm [files...]     run `test` blocks on the bytecode VM
  us check <file.us>          syntax- + type-check without running
  us fmt [-w] <file.us>       print canonical formatting (_w_ = write back)
  us version | --version      print version
  us help | --help            print this help
```

## `us FILE` / `us run FILE [args...]`

Runs a program on the **tree-walking interpreter**. A bare filename is a
shorthand for `us run`.

```sh
us examples/smoke.us
us run examples/smoke.us a b c
```

Extra arguments after the filename are available to the program through
`os.args()`.

The program is parsed and type-checked before it runs. On a type error nothing
executes and the exit code is `1`.

### `us run --vm FILE`

Runs the same program on the **bytecode VM** instead. The flag comes before the
filename; program arguments follow it.

```sh
us run --vm examples/smoke.us
```

Output, errors, and exit code are identical to the tree walker.

## `us compile FILE`

Compiles to bytecode and prints the disassembly without running anything.

```sh
$ us compile hello.us          # hello.us: println("hi")
== <script> ==
   0  get_global    println
   1  push_const    hi
   2  call          argc=1 [_]
   3  pop
```

`us compile` type-checks first, so a type error is reported before any
bytecode is emitted. See [Bytecode VM](vm.md) for the opcode set.

## `us repl`

Starts an interactive session.

```
USGL 0.3.0 - interactive. `exit` to quit.
> let x = 10
> x * 2
=> 20
```
- Bare expression statements print as `=> <repr>`; `nil` results print nothing.
- Incomplete input continues with a `... ` prompt, so multi-line blocks work.
- `exit`, `:q`, or `:quit` quits. Ctrl-D also quits.
- `help` or `:help` lists these hints.
- `:clear`, `:reset`, `:c` reset the interpreter state (all bindings).
- Errors print to stderr and the session continues.
- Statements are evaluated one at a time; the REPL is the only place where file
  and bytes methods are reachable (see [Known gaps](stdlib-reference.md#known-gaps)).
- `os.args()` is always empty in the REPL.

## `us test [files...]`

Runs the `test "name" { ... }` blocks of the given files. With no arguments,
every `*.us` file in the current directory is run.

```
$ us test math_test.us
  ok   square
  FAIL  fails on purpose
       error: two squared is not five
math_test.us: 1 passed, 1 failed

1 passed, 1 failed
```

- `test` blocks are **skipped** by `us run`; only `us test` executes them.
- Program setup code runs before the blocks, and its output is flushed first so
  ordering is deterministic.
- A failing block prints the error message indented under it.
- The exit code is non-zero if any test fails.

### `us test --vm [files...]`

Identical reporting, but the blocks are compiled and executed on the bytecode
VM. Output and exit codes match the tree walker exactly.

## `us check FILE`

Parses and type-checks without executing.

```sh
$ us check bad.us
type error: bad.us
  cannot assign to immutable `x`
```

All errors are reported at once. Exit code `1` if any error is found, `0`
otherwise. See [Type checker](type-checker.md).

## `us fmt [-w] FILE`

Prints the canonical formatting of a file to stdout:

```sh
us fmt FILE      # print to stdout
us fmt -w FILE   # rewrite the file in place
```

The formatter is idempotent — formatting already-formatted output is a no-op,
which the test suite asserts.

## `us version` / `us help`

`us version` prints `us 0.3.0`. `us help` prints the usage text shown above.
`us` with no arguments also prints the usage text, to stderr, and exits `1`.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | Parse error, type error, runtime error, or a failed test |

`os.exit(n)` terminates the program with code `n` and prints nothing. It is a
clean termination, not a failure, and buffered output written before the call is
still flushed. A process killed by a signal reports `status == -1` in a
`process_result`.

## Library API

The same operations are available programmatically.

| Function | Purpose |
| --- | --- |
| `usgl::tokenize` | Source to tokens |
| `usgl::parse_source` | Source to AST (`Program`) |
| `usgl::check_source` | Parse + type-check, returns the error count |
| `usgl::typecheck_source` | Parse + type-check, returns the error strings |
| `usgl::compile_source` | Source to bytecode `Module` |
| `usgl::disassemble_source` | Human-readable bytecode |
| `usgl::run_source` | Tree-walking execution, returns an exit code |
| `usgl::run_source_with_output` | Tree-walking execution with captured output |
| `usgl::run_source_bytecode` | VM execution, returns an exit code |
| `usgl::run_source_bytecode_with_output` | VM execution with captured output |
| `usgl::format_source` | Canonical formatting |
| `usgl::abort_message` | Render an `Abort` as its user-facing message |
