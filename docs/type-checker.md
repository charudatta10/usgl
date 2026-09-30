# Type checker

`src/check.rs` is a static validator that runs **before** execution. `us run`,
`us run --vm`, and `us test` hard-gate on it: a program with any type error
never runs.

## Usage

```sh
us check FILE
```

Output format — every error is reported at once, then the exit code is `1`:

```
$ us check bad.us
type error: bad.us
  cannot assign to immutable `x`
  `math` has no member `nope`
```

Via the library:

```rust
let errors = usgl::typecheck_source(source, "bad.us")?;
assert!(!errors.is_empty());
```

`typecheck_source` returns `Ok(Vec<String>)` of errors. It only returns `Err`
when parsing fails. An empty vector means the program is clean.

## What is checked

- **Binding analysis** — every identifier resolves, with scoped shadowing
- **Mutability** — assigning to a `let`/`const` is an error
- **Function signatures** — parameter counts, parameter types, and return types
- **Builtin and method signatures** — arity and argument types
- **Structs** — declared fields, unknown-field rejection, struct literal shape
- **Enums** — variant existence and payload arity; `match` exhaustiveness is a
  runtime check
- **`?` propagation** — only valid on `Result` values
- **`for` iterable inference** — the loop variable is typed from the collection
- **Module resolution** — calls into an imported file are checked against the
  signatures that file declares
- **Duplicate definitions** — `fn`/binding name collisions in a scope
- **Unknown variables** — reported identically by both engines

## The `any` escape hatch

USGL is statically typed with an optional dynamic value. `any` disables checking
for that subtree, which is what makes `json.parse` results usable without a full
generics system.

The rule is blunt: **every method call on an `any` receiver is a type error**
("type `any` has no method `X`"). To call a method, the receiver needs a
concrete type. This is why `map(...)` (global) works but `arr.map(...)` does
not, and why file and bytes methods are unreachable from the CLI.

## Module resolution

The checker follows `import` and reads the imported file:

- Function signatures, `let` constants, `struct`s, and `enum`s become the
  module's exported types.
- Calls are checked against those declarations, so `area.of("x", 3)` reports
  `expects int` for a parameter declared `int`.
- Dotted paths (`import geo.area`) resolve to nested files, and the binding is
  the last segment.
- Nested imports are loaded so signatures resolve, but a module's imports are
  **not** re-exported — `outer.inner` is a `has no member` error, matching
  runtime.
- A module file that cannot be read, or that fails to parse, leaves the binding
  `any`. That stays a **runtime** error, reported once with a clear message,
  rather than producing two stacked errors.
- Errors found while scanning a module belong to *that* file and are discarded;
  the importer is not blamed for them.

Imported module bodies are **not** fully typechecked — the checker collects their
exported declarations rather than validating every statement inside them.

## Deliberately not checked

| Area | Why |
| --- | --- |
| Exhaustiveness of `match` | A runtime error (`no match arm matched for value ...`) |
| Numeric overflow | Wrapping or saturating arithmetic, no diagnostics |
| Reachability / dead code | Not detected |
| Module bodies | Only exports are collected |
| Dynamic (`any`) operations | By design |

## Interaction with the two engines

The checker runs identically before either engine, so a program that type-checks
cleanly is expected to behave the same on both. Where the checker and the
runtime disagree, the runtime is authoritative: this is a bug worth reporting.
