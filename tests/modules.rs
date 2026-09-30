use std::cell::RefCell;
use std::rc::Rc;

fn tw(src: &str, file: &str) -> String {
    let out: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    match usgl::run_source_with_output(src, file, out.clone()) {
        Ok(code) => format!(
            "exit {code}: {:?}",
            String::from_utf8(out.borrow().clone()).unwrap()
        ),
        Err(e) => format!("ERR {e}"),
    }
}

fn vm(src: &str, file: &str) -> String {
    let out: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));
    match usgl::run_source_bytecode_with_output(src, file, out.clone()) {
        Ok(code) => format!(
            "exit {code}: {:?}",
            String::from_utf8(out.borrow().clone()).unwrap()
        ),
        Err(e) => format!("ERR {e}"),
    }
}

fn setup(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (f, s) in files {
        std::fs::write(dir.join(f), s).unwrap();
    }
    dir
}

/// Run `main` under both the tree walker and the bytecode VM, with `files`
/// written next to it, and require identical output and exit status.
fn assert_parity(name: &str, files: &[(&str, &str)], main: &str) {
    let dir = setup(name, files);
    let file = dir.join("main.us");
    std::fs::write(&file, main).unwrap();
    let f = file.to_string_lossy().to_string();
    let (a, b) = (tw(main, &f), vm(main, &f));
    assert_eq!(
        a, b,
        "{name}: tree walker and VM disagree\n  tw: {a}\n  vm: {b}"
    );
}

#[test]
fn module_member_call() {
    assert_parity(
        "module-member-call",
        &[("m1.us", "fn p() -> int { println(\"in p\")\n return 1 }\n")],
        "import m1\nprintln(str(m1.p()))\n",
    );
}

#[test]
fn module_member_captured_as_value() {
    assert_parity(
        "module-fn-as-value-captured",
        &[("m1.us", "fn p() -> int { return 1 }\n")],
        "import m1\nlet f = m1.p\nprintln(str(f()))\n",
    );
}

#[test]
fn module_member_as_value() {
    assert_parity(
        "module-fn-as-value",
        &[("m1.us", "fn p() -> int { return 1 }\n")],
        "import m1\nprintln(str(m1.p))\n",
    );
}

#[test]
fn nested_import() {
    assert_parity(
        "nested-import",
        &[
            ("other.us", "fn base() -> int { return 7 }\n"),
            (
                "m1.us",
                "import other\nfn call() -> int { return other.base() }\n",
            ),
        ],
        "import m1\nprintln(str(m1.call()))\n",
    );
}

#[test]
fn nested_import_is_cached() {
    assert_parity(
        "nested-import-cached",
        &[
            ("other.us", "fn base() -> int { return 7 }\n"),
            (
                "m1.us",
                "import other\nimport other\nfn call() -> int { return other.base() }\n",
            ),
        ],
        "import m1\nimport m1\nprintln(str(m1.call()))\n",
    );
}

#[test]
fn nested_module_constant() {
    assert_parity(
        "nested-module-const",
        &[
            ("other.us", "let K = 11\n"),
            (
                "m1.us",
                "import other\nfn call() -> int { return other.K }\n",
            ),
        ],
        "import m1\nprintln(str(m1.call()))\n",
    );
}

#[test]
fn module_uses_builtin() {
    assert_parity(
        "module-uses-builtin",
        &[("m1.us", "fn call() -> string { return str(1 + 1) }\n")],
        "import m1\nprintln(m1.call())\n",
    );
}

#[test]
fn module_prints() {
    assert_parity(
        "module-prints",
        &[(
            "m1.us",
            "println(\"loading\")\nfn call() -> int { println(\"calling\")\n return 2 }\n",
        )],
        "import m1\nprintln(str(m1.call()))\n",
    );
}

#[test]
fn module_sees_script_global() {
    assert_parity(
        "module-sees-script-global",
        &[("m1.us", "fn call() -> int { return g }\n")],
        "var g = 5\nimport m1\nprintln(str(m1.call()))\n",
    );
}

#[test]
fn module_has_own_global() {
    assert_parity(
        "module-own-global",
        &[(
            "m1.us",
            "var n = 3\nfn bump() -> int { n = n + 1\n return n }\n",
        )],
        "import m1\nprintln(str(m1.bump()))\nprintln(str(m1.bump()))\n",
    );
}

#[test]
fn module_does_not_leak_globals_to_importer() {
    assert_parity(
        "module-no-leak",
        &[("m1.us", "var hidden = 1\n")],
        "import m1\nprintln(str(hidden))\n",
    );
}

#[test]
fn same_module_name_shadows_import() {
    assert_parity(
        "module-shadows-name",
        &[
            ("other.us", "fn base() -> int { return 7 }\n"),
            (
                "m1.us",
                "import other\nfn call() -> int { return other.base() }\n",
            ),
        ],
        "import other\nimport m1\nprintln(str(other.base()))\nprintln(str(m1.call()))\n",
    );
}

#[test]
fn module_cannot_assign_to_immutable_binding() {
    assert_parity(
        "module-immutable",
        &[(
            "m1.us",
            "let N = 0\nfn bump() -> int { N = N + 1\n return N }\n",
        )],
        "import m1\nprintln(str(m1.bump()))\n",
    );
}

#[test]
fn import_missing_module_errors() {
    assert_parity(
        "module-missing",
        &[],
        "import nope\nprintln(\"unreachable\")\n",
    );
}
