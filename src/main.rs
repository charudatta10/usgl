use std::process::ExitCode;

const USAGE: &str = "\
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
";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("{}", USAGE);
        return ExitCode::from(1);
    }
    let sub = args[1].clone();
    let rest = &args[2..];

    match sub.as_str() {
        "repl" => {
            let _ = usgl::repl::repl();
            ExitCode::SUCCESS
        }
        "test" | "tests" => {
            if rest.first().map(String::as_str) == Some("--vm") {
                ExitCode::from(run_tests(&rest[1..], true))
            } else {
                ExitCode::from(run_tests(rest, false))
            }
        }
        "check" | "parse" | "lint" => match rest.first() {
            Some(path) => ExitCode::from(check(path)),
            None => {
                eprintln!("usage: us {} <file.us>", sub);
                ExitCode::from(1)
            }
        },
        "fmt" => {
            if rest.is_empty() {
                eprintln!("usage: us fmt [-w] <file.us>");
                return ExitCode::from(1);
            }
            let (write_back, path) = if rest[0] == "-w" {
                (true, rest.get(1))
            } else if rest[0] == "--write" {
                (true, rest.get(1))
            } else {
                (false, rest.first())
            };
            match path {
                Some(p) => ExitCode::from(fmt_file(p, write_back)),
                None => {
                    eprintln!("usage: us fmt [-w] <file.us>");
                    ExitCode::from(1)
                }
            }
        }
        "run" => {
            if rest.first().map(String::as_str) == Some("--vm") {
                match rest.get(1) {
                    Some(path) => ExitCode::from(run_file_vm(path)),
                    None => {
                        eprintln!("usage: us run --vm <file.us>");
                        ExitCode::from(1)
                    }
                }
            } else {
                match rest.first() {
                    Some(path) => ExitCode::from(run_file(path, &rest[1..])),
                    None => {
                        eprintln!("usage: us run <file.us> [args...]");
                        ExitCode::from(1)
                    }
                }
            }
        }
        "compile" => match rest.first() {
            Some(path) => ExitCode::from(compile_file(path)),
            None => {
                eprintln!("usage: us compile <file.us>");
                ExitCode::from(1)
            }
        },
        "version" | "--version" | "-V" => {
            println!("us {}", usgl::VERSION);
            ExitCode::SUCCESS
        }
        "help" | "--help" | "-h" => {
            print!("{}", USAGE);
            ExitCode::SUCCESS
        }
        _ => {
            // Treat it as a program file; remaining args go to the program.
            args.remove(0);
            let path = args[0].clone();
            let prog_args = &args[1..];
            ExitCode::from(run_file(&path, prog_args))
        }
    }
}

fn run_file(path: &str, prog_args: &[String]) -> u8 {
    let source = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read `{}`: {}", path, e);
            return 1;
        }
    };
    let program = match usgl::parser::parse(&source, path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if !typecheck_gate(&program, path) {
        return 1;
    }
    let mut interp = usgl::eval::Interp::new(path);
    interp.cli_args = prog_args.to_vec();
    let code = match finish(interp.run(&program, true)) {
        Ok(code) => code,
        Err(code) => {
            flush_out(&interp);
            return code;
        }
    };
    flush_out(&interp);
    code as u8
}

/// Turn a run result into a process exit code. `os.exit(n)` is a clean
/// termination, not a failure: it carries its own code and prints nothing.
fn finish(r: usgl::error::RtResult<i32>) -> Result<u8, u8> {
    match r {
        Ok(code) => Ok(code as u8),
        Err(usgl::error::UsglError::Exit(code)) => Err(code as u8),
        Err(e) => {
            eprintln!("{}", e);
            Ok(1)
        }
    }
}

fn compile_file(path: &str) -> u8 {
    let source = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read `{}`: {}", path, e);
            return 1;
        }
    };
    match usgl::disassemble_source(&source, path) {
        Ok(dis) => {
            print!("{}", dis);
            0
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

/// Run a file on the Phase 3 bytecode VM.
fn run_file_vm(path: &str) -> u8 {
    let source = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read `{}`: {}", path, e);
            return 1;
        }
    };
    let program = match usgl::parser::parse(&source, path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if !typecheck_gate(&program, path) {
        return 1;
    }
    let module = match usgl::compile::compile_program(&program) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let mut vm = usgl::vm::Vm::new(path);
    vm.interp.cli_args = std::env::args().skip(3).collect();
    let code = match finish(vm.run(module, &program, true)) {
        Ok(code) => code,
        Err(code) => {
            flush_out(&vm.interp);
            return code;
        }
    };
    flush_out(&vm.interp);
    code as u8
}

/// Run the static type checker; print all errors and return false if any.
fn typecheck_gate(program: &usgl::ast::Program, path: &str) -> bool {
    let errors = usgl::check::Checker::with_file(path).check(program);
    if errors.is_empty() {
        true
    } else {
        eprintln!("type error: {}", path);
        for e in &errors {
            eprintln!("  {}", e);
        }
        false
    }
}

fn flush_out(interp: &usgl::eval::Interp) {
    use std::io::Write;
    let bytes = interp.drain_out();
    if !bytes.is_empty() {
        let _ = std::io::stdout().lock().write_all(&bytes);
        let _ = std::io::stdout().lock().flush();
    }
}

fn check(path: &str) -> u8 {
    let source = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read `{}`: {}", path, e);
            return 1;
        }
    };
    match usgl::parser::parse(&source, path) {
        Ok(program) => {
            if typecheck_gate(&program, path) {
                println!("OK  {}", path);
                0
            } else {
                1
            }
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

fn fmt_file(path: &str, write_back: bool) -> u8 {
    let source = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read `{}`: {}", path, e);
            return 1;
        }
    };
    let formatted = match usgl::format_source(&source, path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if write_back {
        if let Err(e) = std::fs::write(path, formatted) {
            eprintln!("error: cannot write `{}`: {}", path, e);
            return 1;
        }
        0
    } else {
        print!("{}", formatted);
        0
    }
}

fn run_tests(files: &[String], use_vm: bool) -> u8 {
    let paths: Vec<String> = if files.is_empty() {
        match std::fs::read_dir(".") {
            Ok(entries) => entries
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "us"))
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
            Err(e) => {
                eprintln!("error: cannot list cwd: {}", e);
                return 1;
            }
        }
    } else {
        files.to_vec()
    };
    if paths.is_empty() {
        println!("no .us files found in cwd");
        return 0;
    }

    let mut total_pass = 0usize;
    let mut total_fail = 0usize;
    let mut exit = 0u8;
    for path in &paths {
        let (p, f) = if use_vm {
            run_test_file_vm(path)
        } else {
            run_test_file(path)
        };
        total_pass += p;
        total_fail += f;
        if f > 0 {
            exit = 1;
        }
    }
    println!("\n{} passed, {} failed", total_pass, total_fail);
    exit
}

fn run_test_file(path: &str) -> (usize, usize) {
    let source = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read `{}`: {}", path, e);
            return (0, 1);
        }
    };
    let program = match usgl::parser::parse(&source, path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return (0, 1);
        }
    };
    if !typecheck_gate(&program, path) {
        return (0, 1);
    }
    let tests = usgl::ast::collect_tests(&program);
    if tests.is_empty() {
        return (0, 0);
    }
    let mut interp = usgl::eval::Interp::new(path);
    let global = interp.global.clone();

    // Define top-level fns/structs/enums so tests can reference them.
    let mut decls = Vec::new();
    for stmt in &program.stmts {
        decls.push(stmt.clone());
    }
    let decl_program = usgl::ast::Program {
        stmts: decls,
        eof_comments: Vec::new(),
    };
    if let Err(a) = interp.exec_in_env(&decl_program, &global) {
        eprintln!("{}: setup error: {}", path, usgl::abort_message(&a));
        return (0, tests.len());
    }
    // Program output is buffered, so it has to reach the terminal before the
    // per-block `ok`/`FAIL` lines to keep both engines reporting in one order.
    flush_out(&interp);

    let mut pass = 0usize;
    let mut fail = 0usize;
    for (name, body, depth) in &tests {
        let env = usgl::env::Env::new(Some(global.clone()), Some("<test>".to_string()));
        let tp = usgl::ast::Program {
            stmts: body.clone(),
            eof_comments: Vec::new(),
        };
        let outcome = interp
            .exec_in_env(&tp, &env)
            .map_err(|a| usgl::abort_message(&a));
        flush_out(&interp);
        match outcome {
            Ok(_) => {
                pass += 1;
                println!("  ok  {} {}", "  ".repeat(*depth), name);
            }
            Err(message) => {
                fail += 1;
                println!("  FAIL {} {}", "  ".repeat(*depth), name);
                eprintln!("       {}", message);
            }
        }
    }
    println!("{path}: {} passed, {} failed", pass, fail);
    (pass, fail)
}

/// `us test --vm`: same reporting, but the blocks are compiled and executed on
/// the bytecode VM instead of the tree walker.
fn run_test_file_vm(path: &str) -> (usize, usize) {
    let source = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read `{}`: {}", path, e);
            return (0, 1);
        }
    };
    let program = match usgl::parser::parse(&source, path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            return (0, 1);
        }
    };
    if !typecheck_gate(&program, path) {
        return (0, 1);
    }
    let tests = usgl::ast::collect_tests(&program);
    if tests.is_empty() {
        return (0, 0);
    }
    let module = match usgl::compile::compile_program(&program) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{}", e);
            return (0, 1);
        }
    };
    let mut vm = usgl::vm::Vm::new(path);
    // Run the top-level code so tests can call the file's functions and use
    // whatever globals it set up. `fn main` is not part of a test run.
    if let Err(e) = vm.run(module, &program, false) {
        eprintln!("{}: setup error: {}", path, e);
        flush_out(&vm.interp);
        return (0, tests.len());
    }
    flush_out(&vm.interp);

    let mut pass = 0usize;
    let mut fail = 0usize;
    for (name, body, depth) in &tests {
        let tp = usgl::ast::Program {
            stmts: body.clone(),
            eof_comments: Vec::new(),
        };
        let outcome = usgl::vm::run_test_block(&vm.interp, &tp).map_err(|e| e.to_string());
        flush_out(&vm.interp);
        match outcome {
            Ok(()) => {
                pass += 1;
                println!("  ok  {} {}", "  ".repeat(*depth), name);
            }
            Err(message) => {
                fail += 1;
                println!("  FAIL {} {}", "  ".repeat(*depth), name);
                eprintln!("       {}", message);
            }
        }
    }
    flush_out(&vm.interp);
    println!("{path}: {} passed, {} failed", pass, fail);
    (pass, fail)
}
