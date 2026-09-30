# Bytecode VM

USGL has two engines over one language:

| Engine | Source | Role |
| --- | --- | --- |
| Tree-walking interpreter | `src/eval.rs` | **Reference implementation** |
| Bytecode compiler + stack VM | `src/compile.rs`, `src/vm.rs` | Second engine, must match exactly |

The tree walker is authoritative. When the two engines disagree, the tree
walker is right and the VM is wrong. The test suite enforces this: every
covered snippet must produce identical stdout, stderr, and exit codes on both
(`tests/usgl.rs`, `tests/modules.rs`).

## Running on the VM

```sh
us run --vm FILE       # run a program
us test --vm [FILES]   # run test blocks
us compile FILE        # disassemble
```

## Design

A **register-free stack machine**: every operation pops its operands and pushes
a result. This keeps the compiler simple and the bytecode compact.

```
┌──────────────┐   lexer    ┌─────────┐   parser   ┌──────┐   compile   ┌──────────┐
│  .us source  │ ────────►  │ Tokens  │ ────────►  │ AST  │ ─────────► │ bytecode │
└──────────────┘            └─────────┘            └──────┘            └────┬─────┘
                                                                                │ VM
                                                                                ▼
                                                                          Values
```

A `Chunk` holds a name, a flat `Vec<Op>`, and a shared constant pool. Each
`CompiledFn` carries its chunk, parameter names, local-slot count, and captured
upvalues.

## Disassembly

```
$ us compile hello.us
== <script> ==
   0  get_global    println
   1  push_const    hi
   2  call          argc=1 [_]
   3  pop
```

Named arguments in `call`/`MethodCall` print as a `[...]` list, where `_` marks a
positional argument.

## Opcode set

### Constants and globals

| Opcode | Stack effect |
| --- | --- |
| `push_const N` | push constant `N` |
| `push_nil` / `push_true` / `push_false` / `push_int N` | push a literal |
| `get_global N` / `set_global N` | read/write a global by name index |
| `define_global N immutable` | create a new global binding |

### Locals and upvalues

| Opcode | Stack effect |
| --- | --- |
| `get_local N` / `set_local N` | read/write a local slot |
| `move_down N` | shift a value down N slots |
| `get_upvalue N` / `set_upvalue N` | read/write a captured variable |

### Operators

`add` `sub` `mul` `div` `mod` — all polymorphic, dispatching on runtime value
type. `neg` `not`. Comparisons: `eq` `ne` `lt` `le` `gt` `ge`. `truthy`
normalizes any value to a bool.

### Control flow

`jump N`, `jump_if_false N`, `jump_if_true N`, `loop N`. Targets are patched
after the body is compiled, which is what makes `break`, `continue`, and `else
if` chains work.

### Calls and closures

| Opcode | Notes |
| --- | --- |
| `call argc [names]` | positional plus named arguments |
| `method_call argc name [names]` | method dispatch |
| `closure const_index [captures]` | build a closure over its captured upvalues |
| `return` | |

### Values

`make_array N` `make_struct fields` `make_map keys` `make_enum [ty] name`
`make_enum_unit [ty] name` `index_get` `index_set` `member_get name`
`member_set name` `make_some` `make_none` `make_ok` `make_err` `make_range`
`propagate` (the `?` operator) `iter_to_list`.

### Matching and modules

`match_bind name [slots]`, `no_match`, `raise name`, `import name`, `test`.

## Two design decisions worth knowing

### `Op::Test` is a no-op

`test` blocks compile to a `test` opcode that does nothing during normal
execution. This deliberately matches the tree walker, which also skips them.

`us test --vm` therefore does **not** execute `test` opcodes. It collects the
test bodies while compiling, then compiles and runs each body as a separate
script in a child scope. This keeps the "skip during `run`" behaviour identical
on both engines while still executing blocks under `us test`.

### Imported modules are retained by scope address

A module's bytecode is held through a `Weak` reference so that a module cannot
outlive its interpreter. That meant an imported module could be collected while
its code was still needed.

`Interp.vm_modules` is a registry keyed by the address of the module's
`Rc<Env>` scope, holding a strong `Rc<Module>`. `Vm::run` and `import_module`
register the main module and every import under their scope. Because the key is
the *scope* and the value is a strong reference to code, no `Env` → `Module` →
`Env` cycle is created.

`Interp` also carries `vm_module`, set on the interpreter whenever a compiled
function is entered, so a foreign call (a builtin invoking a compiled closure
passed from the VM) can find the right module. Forks inherit both.

## Shared state

Both engines share one `Env` for globals. That is what makes these cases behave
identically:

- compiled code calling `println`, `map`, `filter`
- a compiled closure mutating a script-level `var`
- a compiled closure handed to `map`/`filter` and invoked by the builtin
- a module file reading a script global

Module files are a **child scope** of the global environment, so they see
builtins and script globals without leaking their own bindings back to the
importer.

## Adding an opcode

1. Add the variant to `Op` in `src/bytecode.rs`.
2. Add its disassembly line in the `disassemble` match.
3. Emit it from `src/compile.rs`.
4. Execute it in the VM loop in `src/vm.rs`.
5. Add a parity test in `tests/usgl.rs` asserting both engines agree.

Steps 2 and 4 are where an incomplete change shows up immediately: `us compile`
prints the mnemonic and `us run --vm` runs it, while the tree walker only
changes if the behaviour is genuinely shared.
