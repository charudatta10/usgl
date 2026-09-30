//! Integration tests for the USGL interpreter (lib API, no external crates).

use std::cell::RefCell;
use std::rc::Rc;

use usgl::run_source_with_output;

fn run_ok(src: &str, expect_exit: i32) -> String {
    let out: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    let code = run_source_with_output(src, "<test>", out.clone())
        .unwrap_or_else(|e| panic!("run failed: {e}"));
    assert_eq!(code, expect_exit, "wrong exit code");
    let text = String::from_utf8(out.borrow().clone()).expect("non-utf8 output");
    text
}

#[test]
fn hello_world() {
    let out = run_ok("println(\"Hello, world!\")", 0);
    assert_eq!(out, "Hello, world!\n");
}

#[test]
fn arithmetic_precedence() {
    let out = run_ok("println(str(2 + 3 * 4))", 0);
    assert_eq!(out, "14\n");
    let out = run_ok("println(str((2 + 3) * 4))", 0);
    assert_eq!(out, "20\n");
}

#[test]
fn let_and_var() {
    let out = run_ok("let a = 1\nvar b = 2\nb = b + a\nprintln(str(b))", 0);
    assert_eq!(out, "3\n");
}

#[test]
fn let_redefinition_rejected() {
    let code = run_source_with_output("let a = 1\nlet a = 2", "<t>", Rc::new(RefCell::new(vec![])));
    let err = code.unwrap_err().to_string();
    assert!(err.contains("already defined"), "got: {err}");
}

#[test]
fn if_else_expression() {
    let out = run_ok(
        "let x = 5\nlet y = if x > 3 { 10 } else { 0 }\nprintln(str(y))",
        0,
    );
    assert_eq!(out, "10\n");
}

#[test]
fn while_loop_break_continue() {
    let out = run_ok(
        "var total = 0\nvar i = 0\nwhile i < 10 {\n    i = i + 1\n    if i % 2 == 0 { continue }\n    if i > 7 { break }\n    total = total + i\n}\nprintln(str(total))",
        0,
    );
    // sums 1+3+5+7 = 16
    assert_eq!(out, "16\n");
}

#[test]
fn for_range_loop() {
    let out = run_ok(
        "var acc = 0\nfor i in 1..5 {\n    acc = acc + i\n}\nprintln(str(acc))",
        0,
    );
    assert_eq!(out, "10\n");
}

#[test]
fn loop_construct() {
    let out = run_ok(
        "var n = 0\nloop {\n    n = n + 1\n    if n == 3 { break }\n}\nprintln(str(n))",
        0,
    );
    assert_eq!(out, "3\n");
}

#[test]
fn structs_and_field_access() {
    let out = run_ok(
        "struct Point { x: int, y: int }\nlet p = Point { x: 3, y: 4 }\nprintln(str(p.x + p.y))",
        0,
    );
    assert_eq!(out, "7\n");
}

#[test]
fn match_on_enum() {
    let src = r#"
enum Status { Pending, Running, Complete, Failed(string) }
let s = Status.Failed("boom")
match s {
    Status.Pending => println("p")
    Status.Failed(msg) => println("f: " + msg)
    _ => println("o")
}
"#;
    let out = run_ok(src, 0);
    assert_eq!(out, "f: boom\n");
}

#[test]
fn functions_recursion() {
    let out = run_ok(
        "fn fib(n: int) -> int {\n    if n < 2 {\n        return n\n    }\n    return fib(n - 1) + fib(n - 2)\n}\nprintln(str(fib(10)))",
        0,
    );
    assert_eq!(out, "55\n");
}

#[test]
fn anonymous_functions_and_higher_order() {
    let out = run_ok(
        "let double = fn(x: int) -> int { x * 2 }\nlet out = [1, 2, 3] |> map(fn(x) => x * 3)\nprintln(str(out))\nprintln(str(double(21)))",
        0,
    );
    assert_eq!(out, "[3, 6, 9]\n42\n");
}

#[test]
fn json_parse_and_index() {
    let out = run_ok(
        "let d = json.parse(\"{\\\"a\\\": [1, 2], \\\"ok\\\": true}\")?\nprintln(str(d[\"a\"][1]))\nprintln(str(d[\"ok\"]))",
        0,
    );
    assert_eq!(out, "2\ntrue\n");
}

#[test]
fn json_stringify_roundtrip() {
    let out = run_ok(
        "let d = json.parse(\"[1, \\\"x\\\", true]\")?\nprintln(json.stringify(d))",
        0,
    );
    assert_eq!(out, "[1,\"x\",true]\n");
}

#[test]
fn result_propagation_with_question() {
    let src = r#"
fn half(n: int) -> Result[int] {
    if n % 2 != 0 {
        return Err("odd")
    }
    return Ok(n / 2)
}
let v = half(8)?
println(str(v))
"#;
    let out = run_ok(src, 0);
    assert_eq!(out, "4\n");
}

#[test]
fn result_error_is_err() {
    let out = run_ok(
        "fn bad() -> Result[int] {\n    return Err(\"nope\")\n}\nlet r = bad()\nprintln(str(r.is_err))",
        0,
    );
    assert_eq!(out, "true\n");
}

#[test]
fn unwrap_property() {
    let out = run_ok(
        "let o = Some(7)\nprintln(str(o.unwrap))\nlet r = Ok(\"hi\")\nprintln(r.unwrap)",
        0,
    );
    assert_eq!(out, "7\nhi\n");
}

#[test]
fn map_properties() {
    let out = run_ok(
        "let m = { \"b\": 2, \"a\": 1 }\nprintln(str(m.keys.sort))\nprintln(str(m.len))",
        0,
    );
    assert_eq!(out, "[a, b]\n2\n");
}

#[test]
fn array_sort() {
    let out = run_ok("let a = [3, 1, 2]\nprintln(str(a.sort))", 0);
    assert_eq!(out, "[1, 2, 3]\n");
}

#[test]
fn string_methods() {
    let out = run_ok("println(\"  hi  \".trim().upper())", 0);
    assert_eq!(out, "HI\n");
}

#[test]
fn strings_length_property() {
    let out = run_ok("println(str(\"abcd\".length))", 0);
    assert_eq!(out, "4\n");
}

#[test]
fn map_literal_shadow_on_call() {
    // A stored map key wins over the built-in method, matching RFC data-as-code.
    let out = run_ok("let m = { \"keys\": \"stored\" }\nprintln(m.keys)", 0);
    assert_eq!(out, "stored\n");
}

#[test]
fn shell_capture() {
    #[cfg(target_os = "windows")]
    let out = run_ok(
        "println(str(process.run(\"cmd\", [\"/c\", \"echo\", \"us\"]).stdout.trim()))",
        0,
    );
    #[cfg(not(target_os = "windows"))]
    let out = run_ok(
        "println(str(process.run(\"sh\", [\"-c\", \"echo us\"]).stdout.trim()))",
        0,
    );
    assert_eq!(out, "us\n");
}

#[test]
fn check_source_rejects_bad_syntax() {
    let r = usgl::check_source("let = 3", "<t>");
    assert!(r.is_err());
    let r = usgl::check_source("fn a() {\n    return 1\n}", "<t>");
    assert!(r.is_ok());
}

#[test]
fn check_source_runs_typechecker() {
    // Well-typed programs pass `us check`.
    let ok = [
        "struct P { x: int }\nlet p = P { x: 1 }\nprintln(str(p.x))",
        "enum C { Red\n Blue }\nlet c = C.Red\nmatch c {\n C.Red => println(\"red\")\n C.Blue => println(\"blue\")\n}",
        "map([1, 2, 3], fn(x) => x * 2)",
        "json.parse(\"1\")?",
        "let s = \"hi\"\nprintln(s.trim())",
        "for ch in \"abc\" {\n println(str(ch))\n}",
        "let fs = fs.read(\"x\")",
    ];
    for src in ok {
        assert!(usgl::check_source(src, "<t>").is_ok(), "expected OK: {src}");
    }

    // Type errors are rejected by `us check`.
    let bad = [
        ("let x: int = \"str\"", "initializer produces"),
        ("let y = 1\ny = 2", "immutable"),
        ("missing_fn(1)", "unknown function"),
        ("struct P { x: int }\nlet p = P { x: 1, y: 2 }", "no field"),
        ("let n = 4\nlet r = n?", "Result"),
        ("enum C { Red\n Blue }\nlet c = C.Red\nmatch c {\n C.Red => println(\"red\")\n C.Green => println(\"green\")\n}",
            "no variant"),
    ];
    for (src, needle) in bad {
        let err = usgl::check_source(src, "<t>").unwrap_err().to_string();
        assert!(
            err.contains(needle),
            "expected `{needle}` in error for: {src}\ngot: {err}"
        );
    }
}

#[test]
fn typecheck_resolves_file_imports() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("check-import");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("mathx.us"),
        "fn square(n: int) -> int { return n * n }\nlet K: int = 11\nstruct P { x: int }\n",
    )
    .unwrap();
    let main = dir.join("main.us");

    // Members of an imported file are checked against its declarations.
    let clean = "import mathx\nprintln(str(mathx.square(3)))\n";
    let ok = usgl::typecheck_source(clean, &main.to_string_lossy()).unwrap();
    assert!(ok.is_empty(), "unexpected errors: {ok:?}");

    let bad = [
        ("import mathx\nmathx.square(\"x\")\n", "expects `int`"),
        ("import mathx\nmathx.nope()\n", "has no member `nope`"),
        ("import mathx\nmathx.K = 1\n", "cannot assign to member"),
    ];
    for (src, needle) in bad {
        std::fs::write(&main, src).unwrap();
        let errs = usgl::typecheck_source(src, &main.to_string_lossy()).unwrap();
        let joined = errs.join("; ");
        assert!(
            !errs.is_empty() && joined.contains(needle),
            "expected a type error containing `{needle}` for: {src}\ngot: {joined:?}"
        );
    }

    // A module that cannot be read is a runtime problem, not a type error.
    let errs = usgl::typecheck_source("import nope\nprintln(str(nope.f()))\n", "<t>").unwrap();
    assert!(errs.is_empty(), "unexpected errors: {errs:?}");
}

#[test]
fn typecheck_resolves_dotted_imports() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("check-dotted");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("geo")).unwrap();
    std::fs::write(
        dir.join("geo").join("area.us"),
        "fn of(w: int, h: int) -> int { return w * h }\n",
    )
    .unwrap();
    let main = dir.join("main.us");

    // A dotted path import is typed the same as a flat one.
    let clean = "import geo.area\nprintln(str(area.of(2, 3)))\n";
    let ok = usgl::typecheck_source(clean, &main.to_string_lossy()).unwrap();
    assert!(ok.is_empty(), "unexpected errors: {ok:?}");

    let errs = usgl::typecheck_source(
        "import geo.area\narea.of(\"x\", 3)\n",
        &main.to_string_lossy(),
    )
    .unwrap();
    let joined = errs.join("; ");
    assert!(
        !errs.is_empty() && joined.contains("expects `int`"),
        "dotted import lost its signature: {joined:?}"
    );
}

#[test]
fn typecheck_does_not_reexport_module_imports() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("check-reexport");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("inner.us"), "fn f() -> int { return 1 }\n").unwrap();
    // `outer` imports `inner` but declares nothing of its own.
    std::fs::write(
        dir.join("outer.us"),
        "import inner\nfn g() -> int { return inner.f() }\n",
    )
    .unwrap();
    let main = dir.join("main.us");

    // `outer`'s own export still checks out.
    let ok = usgl::typecheck_source(
        "import outer\nprintln(str(outer.g()))\n",
        &main.to_string_lossy(),
    )
    .unwrap();
    assert!(ok.is_empty(), "unexpected errors: {ok:?}");

    // `inner` is not visible through `outer` -- that is a runtime error, and the
    // checker must not pretend the member exists.
    let errs = usgl::typecheck_source(
        "import outer\nprintln(str(outer.inner.f()))\n",
        &main.to_string_lossy(),
    )
    .unwrap();
    let joined = errs.join("; ");
    assert!(
        !errs.is_empty() && joined.contains("has no member `inner`"),
        "checker re-exported a module import: {joined:?}"
    );
}

#[test]
fn typecheck_source_reports_error_count() {
    let errs =
        usgl::typecheck_source("let a: int = \"x\"\nlet b: bool = 3\nmissing()", "<t>").unwrap();
    assert_eq!(errs.len(), 3, "one error per bad line: {errs:?}");
}

#[test]
fn format_source_is_stable() {
    let src = "let a=[1,2,3]\nif a[0]>0 {\nprintln(\"yes\")\n}\n";
    let once = usgl::format_source(src, "<t>").unwrap();
    let twice = usgl::format_source(&once, "<t>").unwrap();
    assert_eq!(once, twice, "formatter must be idempotent");
}

#[test]
fn tokenize_basics() {
    let toks = usgl::tokenize("let x = 1 + 2", "<t>").unwrap();
    let kinds: Vec<&str> = toks
        .iter()
        .map(|t| match &t.kind {
            usgl::token::Tok::Let => "let",
            usgl::token::Tok::Ident(_) => "ident",
            usgl::token::Tok::Eq => "=",
            usgl::token::Tok::Int(_) => "int",
            usgl::token::Tok::Plus => "+",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["let", "ident", "=", "int", "+", "int", "other"]);
}

// ================= Phase 3: bytecode VM parity =================
//
// The tree-walking interpreter stays the reference implementation. Every
// snippet below must produce byte-identical output and the same exit code on
// the bytecode VM, so language semantics cannot silently diverge between the
// two engines.

/// Run `src` on both engines and assert they agree on output and exit code.
fn parity(src: &str) -> String {
    let tw_out: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    let tw_code = usgl::run_source_with_output(src, "<parity>", tw_out.clone())
        .unwrap_or_else(|e| panic!("tree-walking run failed: {e}\nsource:\n{src}"));
    let tw_text = String::from_utf8(tw_out.borrow().clone()).expect("non-utf8 output");

    let vm_out: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    let vm_code = usgl::run_source_bytecode_with_output(src, "<parity>", vm_out.clone())
        .unwrap_or_else(|e| panic!("bytecode run failed: {e}\nsource:\n{src}"));
    let vm_text = String::from_utf8(vm_out.borrow().clone()).expect("non-utf8 output");

    assert_eq!(vm_text, tw_text, "output diverged for:\n{src}");
    assert_eq!(vm_code, tw_code, "exit code diverged for:\n{src}");
    tw_text
}

/// Both engines must reject `src` with the same error.
fn parity_error(src: &str) -> String {
    let tw = usgl::run_source_with_output(src, "<parity>", Rc::new(RefCell::new(Vec::new())))
        .err()
        .unwrap_or_else(|| panic!("tree-walking run unexpectedly succeeded\nsource:\n{src}"))
        .to_string();
    let vm =
        usgl::run_source_bytecode_with_output(src, "<parity>", Rc::new(RefCell::new(Vec::new())))
            .err()
            .unwrap_or_else(|| panic!("bytecode run unexpectedly succeeded\nsource:\n{src}"))
            .to_string();
    assert_eq!(vm, tw, "error diverged for:\n{src}");
    tw
}

fn parity_ok(src: &str) -> String {
    parity(src)
}

/// Both engines must agree, whether the snippet succeeds or fails. This is the
/// right check for features the language does not implement yet: the error has
/// to be identical on both engines, not absent.
fn parity_any(src: &str) -> String {
    let tw_out: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    let tw = match usgl::run_source_with_output(src, "<parity>", tw_out.clone()) {
        Ok(code) => format!(
            "exit {code}: {:?}",
            String::from_utf8(tw_out.borrow().clone()).unwrap()
        ),
        Err(e) => format!("ERR {e}"),
    };
    let vm_out: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    let vm = match usgl::run_source_bytecode_with_output(src, "<parity>", vm_out.clone()) {
        Ok(code) => format!(
            "exit {code}: {:?}",
            String::from_utf8(vm_out.borrow().clone()).unwrap()
        ),
        Err(e) => format!("ERR {e}"),
    };
    assert_eq!(vm, tw, "engines diverged for:\n{src}");
    tw
}

#[test]
fn vm_parity_basics() {
    assert_eq!(parity_ok("println(\"Hello, world!\")"), "Hello, world!\n");
    assert_eq!(
        parity_ok("println(str(2 + 3 * 4))\nprintln(str((2 + 3) * 4))"),
        "14\n20\n"
    );
    assert_eq!(
        parity_ok("let a = 1\nvar b = 2\nb = b + a\nprintln(str(b))"),
        "3\n"
    );
    assert_eq!(
        parity_ok("let x = 5\nlet y = if x > 3 { 10 } else { 0 }\nprintln(str(y))"),
        "10\n"
    );
}

#[test]
fn vm_parity_loops() {
    assert_eq!(
        parity_ok(
            "var total = 0\nvar i = 0\nwhile i < 10 {\n    i = i + 1\n    if i % 2 == 0 { continue }\n    if i > 7 { break }\n    total = total + i\n}\nprintln(str(total))"
        ),
        "16\n"
    );
    assert_eq!(
        parity_ok("var s = 0\nfor i in 0..5 { s = s + i }\nprintln(str(s))"),
        "10\n"
    );
    assert_eq!(
        parity_ok("var n = 0\nloop {\n    n = n + 1\n    if n > 3 { break }\n}\nprintln(str(n))"),
        "4\n"
    );
    // Nested loops with break/continue must unwind the right number of locals.
    assert_eq!(
        parity_ok(
            "var out = \"\"\nfor i in 0..3 {\n    for j in 0..3 {\n        if j == 1 { continue }\n        if j == 2 { break }\n        out = out + str(i) + str(j) + \" \"\n    }\n}\nprintln(out)"
        ),
        "00 10 20 \n"
    );
}

#[test]
fn vm_parity_functions_and_closures() {
    assert_eq!(
        parity_ok("fn fib(n: int) -> int {\n    if n < 2 { return n }\n    return fib(n - 1) + fib(n - 2)\n}\nprintln(str(fib(10)))"),
        "55\n"
    );
    assert_eq!(
        parity_ok("let double = fn(x: int) -> int { return x * 2 }\nprintln(str(double(21)))"),
        "42\n"
    );
    // Higher-order builtins calling compiled closures (the VM/interp bridge).
    assert_eq!(
        parity_ok("println(str(map([1, 2, 3], fn(x) => x * 2)))"),
        "[2, 4, 6]\n"
    );
    assert_eq!(
        parity_ok("println(str([1, 2, 3, 4] |> filter(fn(x) => x % 2 == 0)))"),
        "[2, 4]\n"
    );
    // A compiled closure must see globals through the shared environment.
    assert_eq!(
        parity_ok("var k = 7\nprintln(str(map([1, 2], fn(x) => x * k)))"),
        "[7, 14]\n"
    );
    // ...and write to a mutable global it closes over.
    assert_eq!(
        parity_ok("var hits = 0\nfn bump(n: int) -> int { hits = hits + n\n return hits }\nmap([1, 2, 3], bump)\nprintln(str(hits))"),
        "6\n"
    );
}

#[test]
fn vm_parity_data_types() {
    assert_eq!(
        parity_ok("struct P { x: int\n y: string }\nlet p = P { x: 1, y: \"a\" }\nprintln(str(p.x) + p.y)"),
        "1a\n"
    );
    assert_eq!(
        parity_ok(
            "enum S { Pending\n Failed(string)\n Active }\nlet s = S.Failed(\"boom\")\nmatch s {\n S.Pending => println(\"p\")\n S.Failed(m) => println(\"f: \" + m)\n S.Active => println(\"a\")\n}"
        ),
        "f: boom\n"
    );
    assert_eq!(
        parity_ok(
            "let parsed = json.parse(\"{\\\"a\\\": [1, 2, 3]}\")?\nprintln(str(parsed[\"a\"][1]))"
        ),
        "2\n"
    );
    assert_eq!(
        parity_ok("let r: Result[int] = Ok(3)\nprintln(str(r?))"),
        "3\n"
    );
    assert_eq!(
        parity_ok("let m = { \"a\": 1 }\nprintln(str(m[\"a\"]))"),
        "1\n"
    );
}

#[test]
fn vm_parity_recursion_in_closure_and_main() {
    assert_eq!(
        parity_ok("fn main() -> int {\n    println(\"in main\")\n    return 0\n}"),
        "in main\n"
    );
    // Early `return` from inside a block-bodied closure passed to a builtin.
    assert_eq!(
        parity_ok("let fs = map([1, 2, 3], fn(x) { if x == 2 { return 20 }\n return x })\nprintln(str(fs))"),
        "[1, 20, 3]\n"
    );
}

#[test]
fn vm_parity_runtime_errors() {
    // The lib API has no typecheck gate, so these are runtime errors; the
    // message must match the tree-walker's exactly.
    parity_error("let a = 1\nlet a = 2");
    parity_error("println(undefined_name)");
    parity_error("missing_fn(1)");
    parity_error("let x = 1\nx = 2");
    parity_error("let r = fs.read(\"missing.txt\")\nprintln(str(r?))");
    parity_error("println(str(1(2)))");
}

#[test]
fn vm_parity_strings() {
    parity_any(
        r#"let s = "Hello, World"
println(s.to_lower())
println(s.to_upper())
println(str(s.len()))
println(str(s.split(",")))
println(s.replace("World", "There"))
println(str(s.contains("lo")))
println(str(s.starts_with("He")))
println(s.trim())
println(s.slice(0, 5))
println("a" + "b" + str(1 + 1))"#,
    );
}

#[test]
fn vm_parity_arrays() {
    parity_any(
        r#"let a = [5, 3, 1, 4]
println(str(a.len()))
println(str(a.map(fn(x) => x * 2)))
println(str(a.filter(fn(x) => x > 2)))
println(str(a.sort()))
println(str(a.index_of(3)))
println(str(a.first()))
println(str(a.last()))
println(str(a.reverse()))
println(str(a.slice(0, 2)))
println(str(a.contains(4)))
println(str(a.sum()))
println(str([1, 2] + [3]))"#,
    );
}

#[test]
fn vm_parity_maps_and_index() {
    parity_any(
        r#"let m = {"a": 1, "b": 2}
println(str(m["a"]))
println(str(m.a))
println(str(m.keys()))
println(str(m.values()))
println(str(m.len()))
m.a = 9
println(str(m["a"]))"#,
    );
}

#[test]
fn vm_parity_options() {
    parity_any(
        r#"let o: Option[int] = Some(5)
println(str(o.is_some))
println(str(o.unwrap?))
let n: Option[int] = None
println(str(n.is_some))
println(str(n.unwrap_or(0)))"#,
    );
}

#[test]
fn vm_parity_control_flow() {
    parity_any(
        r#"let x = 7
if x > 10 { println("big") } else if x > 5 { println("mid") } else { println("small") }
let y = if x > 5 { "yes" } else { "no" }
println(y)
var n = 0
while n < 5 { n = n + 1 }
println(str(n))
for c in "abc" { println(str(c)) }
for i in 0..3 { for j in 0..2 { println(str(i) + "," + str(j)) } }"#,
    );
}

#[test]
fn vm_parity_early_exit_loops() {
    parity_any(
        r#"var found = -1
for i in 0..10 { if i * i > 20 { found = i
 break } }
println(str(found))
var s = 0
for i in 0..10 { if i % 2 == 1 { continue }
 s = s + i }
println(str(s))
var t = 0
loop { t = t + 1
 if t >= 4 { break } }
println(str(t))"#,
    );
}

#[test]
fn vm_parity_loop_scope_locals() {
    parity_any(
        r#"var acc = ""
for i in 0..3 {
  let dbl = i * 2
  if i == 1 { continue }
  acc = acc + str(dbl) + ";"
}
println(acc)
var r = 0
for i in 0..3 {
  let d = i * 10
  if i == 2 { break }
  r = r + d
}
println(str(r))"#,
    );
}

#[test]
fn vm_parity_structs_and_enums() {
    parity_any(
        r#"struct P { x: int
 y: string }
let p = P { x: 1, y: "a" }
println(str(p.x) + p.y)
enum C { A
 B(int)
 C }
match C.B(5) { C.A => println("a")
 C.B(n) => println(str(n))
 C.C => println("c") }"#,
    );
}

#[test]
fn vm_parity_operators() {
    parity_any(
        r#"println(str(7 / 2))
println(str(7 % 2))
println(str(7.0 / 2.0))
println(str(1 < 2 && 2 < 3))
println(str(true || false))
println(str(!true))
println(str(-5))
println(str(2 * 3 + 4 * 5))
println(str(1 == 1.0))
println(str("a" < "b"))"#,
    );
}

#[test]
fn vm_parity_named_args_and_defaults() {
    parity_any("fn f(a: int, b: int) -> int { return a - b }\nprintln(str(f(b: 1, a: 5)))");
}

#[test]
fn vm_parity_shadowing() {
    // A map key must not shadow the builtin of the same name.
    parity_any("let m = { \"keys\": \"stored\" }\nprintln(m.keys)\nlet n = { \"map\": \"m\" }\nprintln(n.map)");
}

#[test]
fn vm_parity_deep_nesting() {
    parity_any(
        r#"fn f(n: int) -> int { if n == 0 { return 0 }
 return n + f(n - 1) }
println(str(f(10)))
var t = 0
for a in 0..3 { for b in 0..3 { for c in 0..3 { t = t + a * b * c } } }
println(str(t))"#,
    );
}

#[test]
fn vm_parity_property_chains() {
    parity_any(
        r#"let s = "  Trim Me  "
println(str(s.trim().to_lower().len()))
let d = {"a": {"b": 5}}
println(str(d.a.b))
let p = json.parse("{\"l\": [{\"n\": \"x\"}]}")?
println(p.l[0].n)"#,
    );
}

#[test]
fn vm_parity_empty_collections() {
    parity_any("println(str([]))\nprintln(str({}))\nprintln(str([1].map(fn(x) => x)))\nprintln(str([].len()))\nprintln(str(\"\".len()))");
}

#[test]
fn vm_parity_closure_capture() {
    // A closure captures its enclosing `let`/`var` bindings. Mutating a capture
    // from inside the closure has to be visible to the next call, and the
    // capture must stay private to the closure that made it.
    parity_any(
        r#"fn run() -> int {
  var n = 0
  let f = fn(x: int) -> int { n = n + x
   return n }
  f(1)
  return f(2)
}
println(str(run()))"#,
    );
    parity_any(
        r#"fn run() -> int {
  var n = 0
  let f = fn() -> int { n = n + 1
   return n }
  f()
  return f()
}
println(str(run()))"#,
    );
    parity_any(
        r#"fn run() -> int {
  let n = 5
  let f = fn() -> int { return n }
  return f()
}
println(str(run()))"#,
    );
    // A closure calling a top-level function keeps sharing its global.
    parity_any(
        r#"var calls = 0
fn bump() -> int { calls = calls + 1
 return calls }
let f = fn() -> int { return bump() }
println(str(f()))
println(str(f()))"#,
    );
}

#[test]
fn vm_compile_and_disassemble() {
    let src = "fn double(x: int) -> int { return x * 2 }\nprintln(str(double(21)))";
    let module = usgl::compile_source(src, "<t>").unwrap();
    // The script chunk plus `double`.
    assert_eq!(module.funcs.len(), 2, "expected script + one function");

    let text = usgl::disassemble_source(src, "<t>").unwrap();
    assert!(text.contains("double"), "disassembly names the function");
    assert!(text.contains("return"), "disassembly lists instructions");

    // A compile error surfaces as a `UsglError`, not a panic.
    assert!(usgl::compile_source("fn (", "<t>").is_err());
}
