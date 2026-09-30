# Getting started

## Install

USGL is a single dependency-free Rust binary. From a checkout:

```sh
cargo build --release
# target/release/us
```

Prebuilt binaries for Linux, macOS, Windows, iOS, Android, and the web
(WASM) are attached to each [GitHub release](https://github.com/chaito10/usgl/releases).
The release matrix lives in `.github/workflows/release.yml`.

## Hello, world

```usgl
// hello.us
println("Hello, world")
```

```sh
us hello.us
```

Source files use the `.us` extension. A file is a complete program — there is
no `main` requirement, no project layout, and no manifest to run one script.

## Two engines

USGL ships two independent execution engines over the same language:

- the **tree-walking interpreter** (`src/eval.rs`) — the reference implementation
- the **bytecode compiler and stack VM** (`src/compile.rs`, `src/vm.rs`)

```sh
us run examples/smoke.us        # tree walker (default)
us run --vm examples/smoke.us   # bytecode VM
us test examples/tests.us       # tree walker
us test --vm examples/tests.us  # bytecode VM
```

They are required to produce **byte-identical** stdout, stderr, and exit
codes. The test suite asserts this for every snippet it covers
(`tests/usgl.rs`, `tests/modules.rs`). If the two ever disagree, one of them is
a bug — the tree walker wins.

## Your first program

```usgl
// tour.us
struct User {
    name: string
    age: int
}

fn describe(u: User) -> string {
    if u.age >= 18 {
        return u.name + " is an adult"
    }
    return u.name + " is a minor"
}

let users = [User { name: "Alice", age: 30 }, User { name: "Sam", age: 12 }]

for u in users {
    println(describe(u))
}

let adults = filter(users, fn(u) => u.age >= 18)
println(str(len(adults)) + " adult(s)")
```

```sh
us tour.us
```

```
Alice is an adult
Sam is a minor
1 adult(s)
```

## Checks before you run

`us run` and `us test` **hard-gate on a clean type check** — a program with a
type error never executes. To check without running:

```sh
us check tour.us
```

`us check` reports every error it finds at once, then exits `1`:

```
$ us check bad.us
type error: bad.us
  cannot assign to immutable `x`
  `math` has no member `nope`
```

To inspect what the VM will execute:

```sh
us compile tour.us
```

## Testing your code

Put assertions in `test` blocks. They are skipped by `us run` and executed by
`us test`:

```usgl
// math_test.us
fn square(n: int) -> int { return n * n }

test "square" {
    assert_eq(square(3), 9)
}

test "fails on purpose" {
    assert_eq(square(2), 5, "two squared is not five")
}
```

```sh
$ us test math_test.us
  ok   square
  FAIL  fails on purpose
       error: two squared is not five
math_test.us: 1 passed, 1 failed

1 passed, 1 failed
```

`us test` with no arguments runs every `*.us` file in the current directory.
The exit code is non-zero if any test fails.

## Formatting

`us fmt` is the canonical formatter and is idempotent:

```sh
us fmt tour.us     # print to stdout
us fmt -w tour.us  # rewrite the file
```

## Where to go next

- [Language reference](language-reference.md) — the whole surface
- [Standard library](stdlib-reference.md) — every builtin
- [Type checker](type-checker.md) — what is enforced
- [CLI reference](cli-reference.md) — every command
