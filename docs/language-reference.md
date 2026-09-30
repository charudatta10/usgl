# Language reference

This documents the language as **actually implemented** in this repository.
Anything the toolchain does not support is listed explicitly rather than
omitted.

Source of truth: `src/token.rs`, `src/parser.rs`, `src/ast.rs`, `src/check.rs`,
`src/eval.rs`, `src/compile.rs`.

## Contents

- [Lexical structure](#lexical-structure)
- [Values and types](#values-and-types)
- [Bindings](#bindings)
- [Operators](#operators)
- [Control flow](#control-flow)
- [Functions and closures](#functions-and-closures)
- [Arrays, maps, ranges](#arrays-maps-ranges)
- [Structs](#structs)
- [Enums and pattern matching](#enums-and-pattern-matching)
- [Option, Result, and `?`](#option-result-and-)
- [Modules](#modules)
- [Higher-order functions and pipelines](#higher-order-functions-and-pipelines)
- [Test blocks](#test-blocks)

## Lexical structure

### Comments

Both `//` and `#` start a line comment. There are **no block comments**.

```usgl
// a line comment
# also a line comment
```

### Identifiers

Start with a letter or `_`, continue with letters, digits, or `_`. USGL is
case-sensitive: `foo` and `Foo` are different identifiers.

### Literals

| Kind | Examples | Notes |
| --- | --- | --- |
| Integer | `0`, `42`, `1_000_000` | 64-bit signed; `_` separators allowed |
| Float | `3.14`, `1.0`, `2e10` | 64-bit |
| String | `"hi"`, `"a\tb"` | escapes below |
| Char | `'a'`, `'\n'` | a single character |
| Bool | `true`, `false` | |
| Array | `[1, 2, 3]`, `[]` | |
| Map | `{ "a": 1 }`, `{}` | |
| Range | `0..3` | half-open, see [below](#arrays-maps-ranges) |

**There is no `nil` literal.** `nil` is the value produced by statements and
functions that return nothing (`println`, `fs.write`'s `Ok` payload); it has no
source syntax. Writing `nil` is an "unknown variable" error.

String escapes: `\n`, `\t`, `\r`, `\"`, `\\`, `\0`. A backslash before any other
character is an error.

### Keywords

```
fn      let    var     const   if      else    while   for
loop    match  struct  enum    import  export  return  break
continue true   false   Some    None    Ok      Err     test
```

`async`, `await`, `spawn`, `unsafe`, `trait`, and `impl` are also reserved:

| Keyword | Behavior |
| --- | --- |
| `async fn f() { }` | Accepted and ignored — the function is a normal sync function |
| `await e` | Accepted; evaluates `e` and yields `any`. No suspension |
| `unsafe { }` | Accepted and ignored |
| `export fn f() { }` | Accepted and ignored |
| `spawn { }` | **Parse error** — "`spawn` is not implemented" |
| `trait T { }` / `impl T { }` | **Parse error** — "not implemented" |

`in` and `and` / `or` are **not** keywords: `and` parses as an ordinary
identifier, and `||` / `&&` are the only boolean operators.

## Values and types

`type_of(x)` returns the runtime name of a value's type.

| Type | Literal / origin | Notes |
| --- | --- | --- |
| `int` | `42` | 64-bit signed; `/` truncates toward zero (`-5 / 2 == -2`) |
| `float` | `3.14` | always displays with a decimal point (`3.0`) |
| `string` | `"hi"` | immutable, UTF-8; indexing is char-based and yields a **string** |
| `char` | `'a'` | produced by `for c in "abc"` and declared by `strings.chars` |
| `bool` | `true` | |
| `nil` | — | no literal; result of `println` and similar |
| `array` | `[1, 2]` | mutable; heterogeneous in practice |
| `map` | `{ "a": 1 }` | insertion-ordered; keys are strings |
| `struct` | `struct` literal | fixed fields, statically checked |
| `enum` | `enum` constructor | algebraic data type |
| `option` | `Some(1)`, `None` | |
| `result` | `Ok(1)`, `Err("x")` | |
| `range` | `0..3` | printable (`str(0..3)` is `"0..3"`), otherwise internal |
| `bytes` | `Buffer.new(4)` | immutable byte string; no mutation API |
| `function` | `fn` value | first-class |
| `module` | `import`ed or builtin | |
| `file` | `fs.open(p)` | closes on drop |
| `process_result` | `process.run(..)` | |
| `any` | — | the dynamic escape hatch; see [type-checker.md](type-checker.md) |

### Truthiness

`nil`, `false`, `0`, and `0.0` are falsy. **Everything else is truthy** —
including `""`, `[]`, and `{}`.

## Bindings

```usgl
let x = 1          // immutable
var y: int = 0     // mutable, type optional
const Z: int = 10  // immutable
```

Reassigning a `let`/`const` is a **type error**, checked before the program
runs:

```
type error: bad.us
  cannot assign to immutable `x`
```

A `var` at the top level is a script global: a function can read and write it.

```usgl
var g: int = 0
fn bump() -> int { g = g + 1
 return g }
```

The type annotation is optional; without it the checker infers from the
initializer, and falls back to `any`.

## Operators

| Operator | Meaning | Precedence |
| --- | --- | --- |
| `!` | logical not | unary |
| `-` | negation | unary |
| `*` `/` `%` | multiply, divide, remainder | higher |
| `+` `-` | add, subtract | |
| `<` `<=` `>` `>=` | comparison | lower |
| `==` `!=` | equality | |
| `&&` | logical and | lowest |
| `\|\|` | logical or | lowest |

`and` / `or` are **not** operators — use `&&` and `||`.

`==` is structural: arrays, maps, and structs compare by contents, and `1 == 1.0`
is `true`. Two values of non-orderable mixed types compare as equal rather than
erroring, so `sort()` never fails.

```usgl
println(str(7 % 3))   // 1
println(str(-5 / 2))  // -2
println(str(1 == 1.0))// true
```

## Control flow

### `if` / `else`

Works as a statement and as an **expression**:

```usgl
let label = if score >= 50 { "pass" } else { "fail" }
```

`else if` chains as expected.

### `while`, `for .. in ..`, `loop`

```usgl
let i = 0
while i < 3 { i = i + 1 }

for i in 0..3 { println(str(i)) }   // 0, 1, 2

loop { break }
```

`for` iterates ranges, arrays, and strings (yielding chars). **Maps are not
directly iterable** — call `.keys()` or `.values()` first. `break` and
`continue` work in all three loop forms; `continue` in a `for` body still runs
the loop's step.

### `if`-expression restrictions

`break` and `continue` inside an `if` used as an **expression** are a compile
error.

## Functions and closures

```usgl
fn add(a: int, b: int) -> int {
    return a + b
}

let double = fn(x: int) => x * 2
```

- Return type annotation is required in a `fn` declaration.
- `return` is optional in a block-bodied function; the last expression is the
  result. A function with no `return` yields `nil`.
- Recursion is supported.
- Functions are first-class values and can be passed around:

```usgl
fn apply(f: fn, v: int) -> int { return f(v) }
```

- Closures capture their environment. Both engines share the same `Env`, so a
  closure handed to `map` behaves identically on either.

**Not supported:** default parameter values (`fn f(a: int, b: int = 2)` is a
parse error) and named arguments (`f(x: 1)` is a parse error).

## Arrays, maps, ranges

```usgl
let a = [1, 2, 3]
let m = { "a": 1, "b": 2 }

a[0]        // 1
a.push(4)
m["a"]      // 1
m.set("c", 3)
```

Ranges are half-open — `0..3` yields `0, 1, 2`.

Array and map methods are listed in
[Standard library](stdlib-reference.md#array-methods).

## Structs

```usgl
struct User {
    name: string
    age: int
}

let u = User { name: "Alice", age: 30 }
println(u.name)
```

Field names, unknown-field access, and missing fields are type errors. Structs
have no methods — attach behaviour with a `fn` taking the struct as its first
parameter.

## Enums and pattern matching

```usgl
enum Status {
    Pending
    Running
    Complete
    Failed(string)
}

let s = Status.Failed("boom")

match s {
    Status.Pending  => println("waiting")
    Status.Running  => println("working")
    Status.Complete => println("done")
    Status.Failed(e) => println("error: " + e)
}
```

- A variant may carry at most **one** payload.
- `match` arms can bind payload names, and `_` is a catch-all.
- A non-exhaustive `match` is a runtime error; `_` makes it total.
- `match` is a statement, not an expression — it does not produce a value.

## Option, Result, and `?`

```usgl
let maybe: Option[int] = Some(5)
println(str(maybe.is_some()))
println(str(maybe.unwrap_or(0)))
```

```usgl
fn read_config() -> Result[string] {
    let data = fs.read("config.json")?   // unwraps Err by aborting
    return Ok(data)
}
```

`?` on a `Result` returns its `Ok` value, or aborts the program with the `Err`
message. `?` on an `Option` is a **runtime error** — it only unwraps `Result`.

`Result`'s error payload is a plain value, not a type parameter, so the
annotation is `Result[T]`, not `Result[T, E]`.

## Modules

```usgl
import mathx        // mathx.us
import geo.area     // geo/area.us
```

- A module path is dotted; each segment becomes a directory level.
- The file is resolved relative to the **importing file's** directory, so nested
  imports work from any depth.
- The binding is the last segment (`area` for `import geo.area`).
- Module files are a **child scope** of the global environment: they see
  builtins and script globals, and their own bindings do not leak back to the
  importer.
- A module does **not** re-export its own imports.
- Module members are **immutable from the importer**; mutate them from inside
  the module instead.
- The type checker resolves imported files, so `area.of("x", 3)` is a type error
  against `of`'s declared signature. See [type-checker.md](type-checker.md).

Builtin modules (`fs`, `math`, `json`, `time`, `os`, `process`, `strings`,
`Buffer`, `Bytes`) are also pre-bound as globals, so `import` is optional for
them.

## Higher-order functions and pipelines

`map` and `filter` are **global** functions:

```usgl
let doubled = map([1, 2, 3], fn(x) => x * 2)   // [2, 4, 6]
let big = filter([1, 2, 3], fn(x) => x > 1)      // [2, 3]
```

The pipeline operator is rewritten at parse time:

```usgl
let r = [1, 2, 3] |> map(fn(x) => x * 2)   // same as map([1,2,3], fn(x) => x * 2)
```

`a |> f(x)` becomes `f(a, x)`.

> Array *methods* `.map()` / `.filter()` exist at runtime but the type checker
> rejects them. Use the global functions.

## Test blocks

```usgl
test "square" {
    assert_eq(square(3), 9)
}
```

`test` blocks are skipped during normal execution and run by `us test`. See
[CLI reference](cli-reference.md#us-test).

## Known gaps

These are parsed but not implemented, or not implemented at all:

| Feature | Status |
| --- | --- |
| `async` / `await` | Parsed; `await e` evaluates `e` to `any`. `async fn` is a sync function |
| `spawn` | Parse error |
| `unsafe` / `export` | Parsed and ignored |
| `trait` / `impl` | Parse error |
| FFI / `extern` | Reserved; no ABI |
| Block comments `/* */` | Not supported |
| Default parameters, named arguments | Parse errors |
| `nil` literal | No syntax; `nil` is produced, never written |
| Generics | Not implemented; `Array` and `Result[T]` are unparameterized in practice |
| `for k in someMap` | Parse error — use `for k in someMap.keys()` |
| `?` on `Option` | Runtime error (unwraps `Result` only) |
| `[T]` / `Result[T, E]` | Not supported; write `Array` and `Result[T]` |
| `match` as an expression | Not supported; a statement only |
| Enum payloads | At most one, not zero-or-more |
| Methods on `struct` | No `impl`; use free functions taking the struct |
