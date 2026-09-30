# Standard library reference

Every builtin available to a USGL program. The nine builtin modules are
**already bound as globals**, so `import` is optional for them; `import fs` also
works.

Both engines call the same implementation, so this reference applies to the
tree walker and the bytecode VM identically.

- [Global functions](#global-functions)
- [`fs`](#fs)
- [`json`](#json)
- [`math`](#math)
- [`strings`](#strings)
- [`time`](#time)
- [`os`](#os)
- [`process`](#process)
- [`Buffer` and `Bytes`](#buffer-and-bytes)
- [String methods](#string-methods)
- [Array methods](#array-methods)
- [Map methods](#map-methods)
- [`Option` methods](#option-methods)
- [`Result` methods](#result-methods)
- [File methods](#file-methods)
- [Property access (no parentheses)](#property-access-no-parentheses)
- [Known gaps](#known-gaps)

## Global functions

| Function | Signature | Behaviour |
| --- | --- | --- |
| `println(...)` | `(any...) -> nil` | Prints all arguments joined by a space, then a newline |
| `print(...)` | `(any...) -> nil` | Same, without the newline |
| `assert(cond)` | `(any) -> nil` | Fails when `cond` is falsy |
| `assert_eq(a, b)` | `(any, any) -> nil` | Fails when `a != b`; structural equality |
| `shell(cmd)` | `(string) -> string` | Runs a shell command, returns **stdout** |
| `type_of(v)` | `(any) -> string` | Runtime type name |
| `str(v)` | `(any) -> string` | Human-readable form, same as `println` uses |
| `len(v)` | `(any) -> int` | Length of a string (chars), array, map, or bytes |
| `map(array, f)` | `(array, fn) -> array` | Applies `f` to each element, returns a new array |
| `filter(array, f)` | `(array, fn) -> array` | Keeps elements where `f` is truthy |

`str()` and `println()` render values for humans: strings unquoted, arrays as
`[1, 2]`, maps as `{ a: 1 }`, `Some(x)` / `Ok(x)`, `Bytes[3]`.

`assert` and `assert_eq` accept an optional trailing message at runtime, but the
type checker fixes their arity, so pass the message only through the lib API.

`len` has no overload for `struct`, `enum`, `range`, or scalars — those are a
runtime error.

## `fs`

| Member | Returns | Behaviour |
| --- | --- | --- |
| `fs.read(path)` | `Result<string>` | Reads a UTF-8 file |
| `fs.write(path, content)` | `Result<nil>` | Writes (truncates) |
| `fs.append(path, content)` | `Result<nil>` | Appends |
| `fs.exists(path)` | `bool` | True for files **and** directories |
| `fs.mkdir(path)` | `Result<nil>` | Creates all missing directories |
| `fs.remove(path)` | `Result<nil>` | Removes a **file** (not a directory) |
| `fs.list(dir)` | `array<string>` | Sorted `dir/name` paths, joined with `/` |
| `fs.directories(dir)` | `array<string>` | Same, filtered to directories |
| `fs.glob(pattern)` | `array<string>` | One directory level; supports `*` and `?` only |
| `fs.open(path)` | `file` | Opens read+write, creating the file |

Caveats:

- `fs.list` and `fs.directories` are **declared** as `Result<array<string>>`
  but actually return a bare array and raise a **runtime error** on failure.
- `fs.open` returns a `file`, not a `Result`, so `fs.open(p)?` is a type error.
- `fs.glob` has no `**` recursion, no character classes, and needs `/`
  separators. Paths are always built with `/`, including on Windows.
- File methods are unreachable from `us run` — see [Known gaps](#known-gaps).

## `json`

| Member | Returns | Behaviour |
| --- | --- | --- |
| `json.parse(text)` | `Result<any>` | Objects become maps, arrays arrays, decimals floats, `null` nil |
| `json.stringify(value)` | `string` | Compact JSON |

- The parser handles `\uXXXX` escapes including surrogate pairs, and rejects
  trailing characters after the top-level value.
- `json.stringify` **cannot** serialize `bytes`, `enum`, `result`, `function`,
  `module`, `file`, `process_result`, `range`, or `type` — a **runtime error**,
  not an `Err` value.
- Structs serialize as objects; `Some(v)` serializes as `v` and `None` as
  `null`.
- Pretty-printing via a `pretty` argument is implemented internally but the
  argument syntax does not parse, so it is unreachable.

## `math`

All members return `float` and widen integer arguments. Whole results print with
a `.0` suffix.

| Member | Returns | Notes |
| --- | --- | --- |
| `math.abs(x)` | `float` | |
| `math.floor(x)`, `math.ceil(x)`, `math.round(x)`, `math.trunc(x)` | `float` | `round` is half-away-from-zero |
| `math.sqrt(x)` | `float` | Runtime error for negatives |
| `math.cbrt(x)` | `float` | Works for negatives |
| `math.sin/cos/tan(x)` | `float` | Radians |
| `math.asin/acos/atan(x)` | `float` | `asin`/`acos` return NaN out of domain |
| `math.log(x)`, `math.log2(x)`, `math.log10(x)` | `float` | Runtime error for `x <= 0` |
| `math.exp(x)` | `float` | |
| `math.pow(a, b)` | `float` | |
| `math.min(a, b, ...)` | `float` | Variadic; folds from `+inf` |
| `math.max(a, b, ...)` | `float` | Variadic; folds from `-inf` |

`math.min` / `math.max` are declared as two-argument functions returning `any`
but are variadic and always return `float` at runtime. `math.pi` exists only as
a call (`math.pi()`); the bare `math.pi` form is a known inconsistency.

## `strings`

| Member | Returns | Behaviour |
| --- | --- | --- |
| `strings.upper(s)` / `lower(s)` | `string` | Unicode-aware |
| `strings.trim(s)` | `string` | Both ends |
| `strings.trim_start(s)` / `trim_end(s)` | `string` | |
| `strings.reverse(s)` | `string` | Reverses characters, not bytes |
| `strings.length(s)` | `int` | Character count |
| `strings.repeat(s, n)` | `string` | Runtime error unless `0 <= n <= 100000` |
| `strings.replace(s, old, new)` | `string` | Replaces **all** occurrences |
| `strings.starts_with(s, sub)` | `bool` | |
| `strings.ends_with(s, sub)` | `bool` | |
| `strings.contains(s, sub)` | `bool` | |
| `strings.char_at(s, i)` | `string` | Returns a 1-character string; runtime error out of bounds |
| `strings.split(s, sep)` | `array<string>` | Keeps empty fields |
| `strings.join(items, sep)` | `string` | `str()`-renders each element |
| `strings.chars(s)` | `array<char>` | Actually an array of 1-character **strings** |

## `time`

| Member | Returns | Behaviour |
| --- | --- | --- |
| `time.sleep(ms)` | `nil` | Runtime error for negative input |
| `time.millis()` | `int` | Milliseconds since the Unix epoch |
| `time.now()` | `string` | UTC, fixed format `YYYY-MM-DD HH:MM:SS UTC` |

`time.now` has no format arguments, no local time, and no date arithmetic.

## `os`

| Member | Returns | Behaviour |
| --- | --- | --- |
| `os.name()` | `string` | `"windows"`, `"linux"`, `"macos"`, … |
| `os.env(key)` | `any` | `Some(string)` or `None` |
| `os.args()` | `array<string>` | Program arguments |
| `os.cwd()` | `string` | Empty string on failure |
| `os.exit(code)` | — | Terminates with that exit code; does not return |

`os.args` is only populated by the CLI; it is empty via the lib API and in the
REPL.

## `process`

| Member | Returns | Behaviour |
| --- | --- | --- |
| `process.run(cmd, args)` | `process_result` | Spawns `cmd` directly, no shell |
| `process.shell(cmd)` | `string` | Runs through the platform shell |

A `process_result` exposes `stdout`, `stderr`, `status`, and `ok`
(`status == 0`) as **properties**. `status` is `-1` if the child was killed by a
signal.

`shell` and `process.shell` return stdout only — stderr is discarded and a
non-zero exit status is not reported. Use `process.run` to see either.

`process.shell` is declared as `Result<string>` but returns a plain string, so
using `?` on it is a type error.

## `Buffer` and `Bytes`

| Member | Returns | Behaviour |
| --- | --- | --- |
| `Buffer.new(n)` | `bytes` | `n` zero bytes |
| `Bytes.new(n)` | `bytes` | Identical to `Buffer.new` |

`Buffer` and `Bytes` are **aliases for the same runtime type**. There is no
resize, write, slice, or string/hex conversion, and no buffer mutation of any
kind.

## String methods

Available on any `string` value.

| Method | Returns |
| --- | --- |
| `len()` | `int` (character count) |
| `upper()`, `lower()`, `trim()`, `trim_start()`, `trim_end()`, `reverse()` | `string` |
| `split(sep)` | `array<string>` |
| `lines()` | `array<string>` |
| `chars()` | `array<string>` of 1-character strings |
| `starts_with(sub)`, `ends_with(sub)`, `contains(sub)` | `bool` |
| `replace(old, new)` | `string` (all occurrences) |
| `repeat(n)` | `string` |
| `char_at(i)` | `string` |
| `index_of(sub)` | `Option<int>` — a **byte** offset |

`index_of` reports a byte offset while `char_at` is character-indexed, so the
two disagree on non-ASCII input.

## Array methods

| Method | Returns | Notes |
| --- | --- | --- |
| `push(v)` | `nil` | Mutates |
| `pop()` | `any` | Mutates; runtime error on an empty array |
| `len()` | `int` | |
| `contains(v)` | `bool` | Structural |
| `join(sep)` | `string` | |
| `sort()` | `array` | A **new** sorted array; never fails |
| `len()`, `is_empty()`, `first()`, `last()`, `index_of()`, `map()`, `filter()`, `foreach()`, `find()`, `reverse()`, `sort_in_place()` | | **Runtime only — the type checker rejects these** |

Use the global `map` / `filter` and `len(x)`. `sort_in_place` panics in Rust
rather than raising a USGL error; do not call it.

## Map methods

| Method | Returns | Notes |
| --- | --- | --- |
| `len()` | `int` | |
| `keys()` | `array<string>` | Insertion order |
| `values()` | `array` | Insertion order |
| `get(k)` | `Option<any>` | |
| `set(k, v)` | `nil` | Mutates |
| `has(k)` | `bool` | Runtime only |
| `delete(k)` | `nil` | Mutates; runtime only |

## `Option` methods

| Method | Returns |
| --- | --- |
| `is_some()`, `is_none()` | `bool` |
| `unwrap()` | the contained value |
| `unwrap_or(default)` | the value or the default |
| `expect(msg)` | the value; runtime only |

## `Result` methods

| Method | Returns |
| --- | --- |
| `is_ok()`, `is_err()` | `bool` |
| `unwrap()` | the `Ok` value |
| `unwrap_or(default)` | runtime only |
| `expect(msg)` | runtime only |
| `ok()` | `Option` of the `Ok` value |
| `err()` | `Option` of the `Err` value |

## File methods

Reachable through the lib API and REPL; see [Known gaps](#known-gaps).

| Method | Returns |
| --- | --- |
| `write(content)` | `nil` |
| `write_line(content)` | `nil` |
| `read_all()` | `Result<string>` |
| `read_line()` | `Result<string>`; `Err("end of file")` at EOF |
| `close()` | `nil`; idempotent |

A file also closes automatically when it goes out of scope.

## Property access (no parentheses)

Several values expose members as properties rather than methods:

| Receiver | Properties |
| --- | --- |
| `string` | `length` |
| `array` | `length`, `sort` (sorted copy), `isEmpty` |
| `map` | `keys`, `values`, `len`, `length` — a stored key wins first |
| `bytes` | `length` |
| `file` | `path`, `name` |
| `process_result` | `stdout`, `stderr`, `status`, `ok` |
| `Option` / `Result` | `is_some`, `is_none`, `unwrap`, `is_ok`, `is_err`, `ok`, `err` |
| `struct` | its fields |

## Known gaps

These work at runtime but are **rejected by the type checker**, so `us run`,
`us run --vm`, and `us test` cannot reach them. They work only through the lib
API or the REPL:

- All `bytes` methods (`len`, `get`, `to_array`) and all `file` methods —
  `Buffer.new` and `fs.open` are typed `any`, and every method call on an `any`
  receiver is an error.
- `array.map`, `array.filter`, `array.first`, `array.last`, `array.index_of`,
  `array.foreach`, `array.find`, `array.reverse`, `array.is_empty`
- `map.has`, `map.delete`, `str.lines`, `str.index_of`, `Option.expect`,
  `Result.expect`, `Result.unwrap_or`

Additionally:

- `s.length()` is accepted by the checker but is **not** implemented; use the
  property `s.length`.
- `p.stdout()`, `p.status()`, `p.ok()` on a `process_result` are accepted by
  the checker but not implemented; use the properties.
- There is no `collections`, `iterators`, `memory`, `thread`, `env`, `tcp`,
  `http`, `toml`, `yaml`, `csv`, `sqlite`, `crypto`, `regex`, or `compression`
  module, despite the RFC's stdlib list.
