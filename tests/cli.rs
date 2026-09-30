//! End-to-end checks for the `us` binary, in particular the `--vm` flags.
//! The lib-API tests cover semantics; these cover the wiring.

use std::path::{Path, PathBuf};
use std::process::Command;

fn us() -> PathBuf {
    // `CARGO_BIN_EXE_<name>` is set by cargo for integration tests.
    PathBuf::from(env!("CARGO_BIN_EXE_us"))
}

fn tmpdir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[derive(Debug)]
struct Output {
    stdout: String,
    stderr: String,
    code: i32,
}

fn run(args: &[&str]) -> Output {
    let out = Command::new(us())
        .args(args)
        .output()
        .expect("failed to run `us`");
    Output {
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        code: out.status.code().unwrap_or(-1),
    }
}

fn write(dir: &Path, name: &str, source: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, source).unwrap();
    p
}

#[test]
fn run_and_run_vm_agree() {
    let dir = tmpdir("cli-run");
    let f = write(
        &dir,
        "main.us",
        r#"let users = [{"name": "ada"}, {"name": "linus"}]
let names = users |> map(fn(u) => u.name)
println(str(names))
var total = 0
for n in 0..4 { total = total + n }
println(str(total))"#,
    );
    let path = f.to_string_lossy().into_owned();
    let tw = run(&["run", &path]);
    let vm = run(&["run", "--vm", &path]);
    assert_eq!(tw.code, 0, "tree walker failed: {}", tw.stderr);
    assert_eq!(vm.stdout, tw.stdout, "VM output diverged");
    assert_eq!(vm.code, tw.code, "VM exit code diverged");
    assert_eq!(tw.stdout, "[ada, linus]\n6\n");
}

#[test]
fn run_vm_reports_runtime_errors_with_exit_1() {
    let dir = tmpdir("cli-run-vm-err");
    let f = write(&dir, "main.us", "println(nope)\n");
    let path = f.to_string_lossy().into_owned();
    let tw = run(&["run", &path]);
    let vm = run(&["run", "--vm", &path]);
    assert_eq!(vm.code, 1);
    assert_eq!(vm.stdout, tw.stdout);
    assert!(
        vm.stderr.contains("unknown variable `nope`"),
        "{}",
        vm.stderr
    );
    assert!(
        tw.stderr.contains("unknown variable `nope`"),
        "{}",
        tw.stderr
    );
}

#[test]
fn run_vm_exits_1_when_main_returns_err() {
    let dir = tmpdir("cli-run-vm-err-result");
    let f = write(
        &dir,
        "main.us",
        "fn main() -> int {\n  return Err(\"boom\")\n}\n",
    );
    let path = f.to_string_lossy().into_owned();
    let tw = run(&["run", &path]);
    let vm = run(&["run", "--vm", &path]);
    assert_eq!(vm.stdout, tw.stdout, "VM output diverged");
    assert_eq!(vm.code, 1);
}

#[test]
fn compile_prints_disassembly() {
    let dir = tmpdir("cli-compile");
    let f = write(&dir, "main.us", "println(\"hi\")\n");
    let path = f.to_string_lossy().into_owned();
    let out = run(&["compile", &path]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("<script>"), "{}", out.stdout);
    assert!(out.stdout.contains("get_global"), "{}", out.stdout);
    assert!(out.stdout.contains("println"), "{}", out.stdout);
}

#[test]
fn test_and_test_vm_agree() {
    let dir = tmpdir("cli-test");
    let f = write(
        &dir,
        "main.us",
        r#"fn double(x: int) -> int { return x * 2 }
var seen = 0
test "passes" { assert_eq(double(21), 42) }
test "sees setup" { seen = seen + 1
  assert_eq(seen, 1) }
test "fails" { assert_eq(double(2), 5) }"#,
    );
    let path = f.to_string_lossy().into_owned();
    let tw = run(&["test", &path]);
    let vm = run(&["test", "--vm", &path]);
    assert_eq!(tw.code, 1, "a failing suite must exit non-zero");
    assert_eq!(vm.stdout, tw.stdout, "VM test report diverged");
    assert_eq!(vm.code, tw.code, "VM test exit code diverged");
    assert!(tw.stdout.contains("ok"), "{}", tw.stdout);
    assert!(tw.stdout.contains("passes"), "{}", tw.stdout);
    assert!(tw.stdout.contains("FAIL"), "{}", tw.stdout);
    assert!(tw.stdout.contains("fails"), "{}", tw.stdout);
    assert_eq!(tw.stderr, vm.stderr, "VM test diagnostics diverged");
    assert!(
        tw.stderr.contains("assertion failed: 4 != 5"),
        "{}",
        tw.stderr
    );
}

#[test]
fn test_vm_passes_a_green_file() {
    let dir = tmpdir("cli-test-green");
    let f = write(
        &dir,
        "main.us",
        "fn inc(n: int) -> int { return n + 1 }\ntest \"inc\" {\n  assert_eq(inc(1), 2)\n}\n",
    );
    let path = f.to_string_lossy().into_owned();
    let tw = run(&["test", &path]);
    let vm = run(&["test", "--vm", &path]);
    assert_eq!(tw.code, 0, "{}", tw.stderr);
    assert_eq!(vm.code, 0, "{}", vm.stderr);
    assert_eq!(vm.stdout, tw.stdout);
}

#[test]
fn run_vm_follows_imports() {
    let dir = tmpdir("cli-import");
    write(
        &dir,
        "mathx.us",
        "fn square(n: int) -> int { return n * n }\n",
    );
    write(
        &dir,
        "lib.us",
        "import mathx\nfn quad(n: int) -> int { return mathx.square(mathx.square(n)) }\n",
    );
    // `import` binds only the module's own name; its imports stay inside it.
    let f = write(
        &dir,
        "main.us",
        "import lib\nimport mathx\nprintln(str(lib.quad(3)))\nprintln(str(mathx.square(4)))\n",
    );
    let path = f.to_string_lossy().into_owned();
    let tw = run(&["run", &path]);
    let vm = run(&["run", "--vm", &path]);
    assert_eq!(tw.code, 0, "{}", tw.stderr);
    assert_eq!(
        vm.stdout, tw.stdout,
        "VM output diverged:\n{}\n{}",
        tw.stdout, vm.stdout
    );
    assert_eq!(tw.stdout, "81\n16\n");
}

#[test]
fn a_module_does_not_re_export_its_imports() {
    let dir = tmpdir("cli-import-scope");
    write(&dir, "inner.us", "fn n() -> int { return 1 }\n");
    write(
        &dir,
        "outer.us",
        "import inner\nfn m() -> int { return inner.n() }\n",
    );
    let f = write(
        &dir,
        "main.us",
        "import outer\nprintln(str(outer.m()))\nprintln(str(inner.n()))\n",
    );
    let path = f.to_string_lossy().into_owned();
    let tw = run(&["run", &path]);
    let vm = run(&["run", "--vm", &path]);
    // Both engines print the first line and then fail the same way.
    assert_eq!(
        tw.stdout, vm.stdout,
        "VM output diverged:\n{}\n{}",
        tw.stdout, vm.stdout
    );
    assert_eq!(
        tw.stderr, vm.stderr,
        "VM error diverged:\n{}\n{}",
        tw.stderr, vm.stderr
    );
    assert!(
        tw.stderr.contains("unknown variable `inner`"),
        "{}",
        tw.stderr
    );
}

#[test]
fn help_lists_the_vm_flags() {
    let out = run(&["help"]);
    assert_eq!(out.code, 0);
    assert!(out.stdout.contains("us run --vm"), "{}", out.stdout);
    assert!(out.stdout.contains("us compile"), "{}", out.stdout);
    assert!(out.stdout.contains("us test --vm"), "{}", out.stdout);
}

#[test]
fn os_exit_uses_its_own_code_on_both_engines() {
    let dir = tmpdir("os-exit");
    let f = write(
        &dir,
        "main.us",
        "println(\"before\")\nos.exit(3)\nprintln(\"after\")\n",
    );
    let path = f.to_string_lossy().into_owned();

    for args in [vec!["run", &path], vec!["run", "--vm", &path]] {
        let out = run(&args);
        assert_eq!(out.code, 3, "{args:?} should exit 3, got {out:?}");
        // Buffered output before the exit is flushed; nothing after it runs.
        assert_eq!(out.stdout, "before\n", "{args:?}");
        // A requested exit is a clean termination, not an error message.
        assert_eq!(out.stderr, "", "{args:?}");
    }
}

#[test]
fn os_exit_zero_succeeds() {
    let dir = tmpdir("os-exit-zero");
    let f = write(&dir, "main.us", "os.exit(0)\n");
    let path = f.to_string_lossy().into_owned();
    let out = run(&["run", &path]);
    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stderr, "", "{out:?}");
}
