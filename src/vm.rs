use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::ast;
use crate::bytecode::{Cap, CompiledFn, Op};
use crate::compile::Module;
use crate::env::Env;
use crate::error::{RtResult, UsglError};
use crate::eval::{Abort, Arg, Interp};
use crate::value::*;

fn rt(msg: impl Into<String>) -> UsglError {
    UsglError::rt(msg.into(), None)
}

fn run_er(r: crate::eval::EResult<Value>) -> RtResult<Value> {
    r.map_err(|a| match a {
        Abort::Err(e) => e,
        _ => UsglError::rt("internal: control flow escaped the VM", None),
    })
}

struct Frame {
    func: Rc<CompiledFn>,
    ip: usize,
    /// Stack index of this frame's first local slot (its first argument).
    base: usize,
    /// Stack length to restore when this frame returns: the slot the callee
    /// occupied in the caller. Keeping the callee slot inside the frame is what
    /// makes `truncate` on return leave the caller's operand stack intact.
    ret_to: usize,
    /// The script chunk: its `Return` (or falling off its end) ends the run
    /// rather than producing a value for a caller.
    is_script: bool,
}

/// A stack-based bytecode VM. Holds an `Interp` so builtins, modules, the
/// global environment and the output buffer are shared with the tree-walking
/// interpreter (a compiled closure handed to `map` therefore still runs).
pub struct Vm {
    pub interp: Interp,
    module: Rc<Module>,
    stack: Vec<Value>,
    frames: Vec<Frame>,
}

enum CmpOp {
    Lt,
    Le,
    Gt,
    Ge,
}

impl Vm {
    pub fn new(file: &str) -> Self {
        with_out(file, Rc::new(RefCell::new(Vec::new())))
    }

    pub fn drain_out(&self) -> Vec<u8> {
        self.interp.drain_out()
    }

    /// Run the compiled module like `Interp::run`: top-level statements, then
    /// `fn main` if present. Returns a process exit code.
    pub fn run(&mut self, module: Module, program: &ast::Program, run_main: bool) -> RtResult<i32> {
        let module = module.linked();
        *self.interp.vm_module.borrow_mut() = Some(module.clone());
        self.interp
            .retain_module(&self.interp.global.clone(), module.clone());
        self.module = module;
        // A function of this module resolves its free globals in the global
        // environment, even when a later call runs it on a forked VM.
        for f in self.module.funcs.iter() {
            f.set_scope(self.interp.global.clone());
        }
        self.run_script()?;
        if !run_main {
            return Ok(0);
        }
        if let Some(main) = ast::find_main(program) {
            let name = match &main.kind {
                ast::StmtKind::Fn { name, .. } => name.clone(),
                _ => unreachable!(),
            };
            let value = self
                .interp
                .global
                .get(&name)
                .ok_or_else(|| rt(format!("missing `fn {}` after script run", name)))?;
            let value = self.call_value(&value, Vec::new(), self.stack.len())?;
            if let Value::Res(Res::Err(e)) = value {
                self.interp
                    .write_out(&format!("error: {}\n", err_message(&e)));
                return Ok(1);
            }
        }
        Ok(0)
    }

    fn run_script(&mut self) -> RtResult<()> {
        let script = self.module.funcs[0].clone();
        // The script chunk is a frame like any other: its locals occupy the
        // bottom of the stack, so `GetLocal`/`SetLocal` address them directly
        // and the operand stack grows above.
        self.frames.push(Frame {
            func: script,
            ip: 0,
            base: 0,
            ret_to: 0,
            is_script: true,
        });
        while !self.frames.is_empty() {
            self.step()?;
        }
        self.stack.clear();
        Ok(())
    }

    fn current_op(&mut self) -> RtResult<Option<Op>> {
        let f = self.frames.last_mut().unwrap();
        let ops = &f.func.chunk.ops;
        if f.ip >= ops.len() {
            // Falling off the end only happens for the script chunk: compiled
            // functions always end in an explicit `Return`.
            if !f.is_script {
                return Err(rt("internal: function chunk ended without a return"));
            }
            self.frames.clear();
            return Ok(None);
        }
        let op = ops[f.ip].clone();
        f.ip += 1;
        Ok(Some(op))
    }

    fn pop(&mut self) -> Value {
        self.stack.pop().unwrap_or(Value::Nil)
    }

    /// Top of stack without removing it.
    fn peek(&self) -> &Value {
        self.stack.last().unwrap_or(&Value::Nil)
    }

    fn pop2(&mut self) -> (Value, Value) {
        let r = self.pop();
        let l = self.pop();
        (l, r)
    }

    fn const_str(&self, i: u32) -> String {
        // Constant operands are indices into the *running chunk's* pool, which
        // is what lets a function from another module run here.
        let consts = match self.frames.last() {
            Some(f) => &f.func.chunk.consts,
            None => &self.module.consts,
        };
        match consts.get(i as usize) {
            Some(Value::Str(s)) => s.to_string(),
            Some(other) => display(other),
            None => format!("<const {}>", i),
        }
    }

    fn args_from_names(&self, names: &[Option<u32>], values: Vec<Value>) -> Vec<Arg> {
        let consts = match self.frames.last() {
            Some(f) => f.func.chunk.consts.clone(),
            None => self.module.consts.clone(),
        };
        values
            .into_iter()
            .enumerate()
            .map(|(i, v)| {
                let name =
                    names
                        .get(i)
                        .and_then(|n| *n)
                        .and_then(|idx| match consts.get(idx as usize) {
                            Some(Value::Str(s)) => Some(s.to_string()),
                            _ => None,
                        });
                (name, v)
            })
            .collect()
    }

    // ---------------- globals ----------------
    //
    // Globals live in the interpreter's environment, so compiled code and the
    // tree-walking side (and any detached call a builtin makes) see one set of
    // bindings, with the same mutability rules.

    fn lookup_global(&self, name: &str) -> RtResult<Value> {
        self.interp
            .global
            .get(name)
            .ok_or_else(|| rt(format!("unknown variable `{}`", name)))
    }

    fn assign_global(&mut self, name: &str, value: Value) -> RtResult<()> {
        self.interp.global.assign(name, value)
    }

    fn define_global(&mut self, name: &str, value: Value, mutable: bool) -> RtResult<()> {
        self.interp.global.define(name, value, mutable)
    }

    fn import_module(&mut self, full: &str) -> RtResult<()> {
        let bind = full.rsplit('.').next().unwrap_or(full).to_string();
        if let Some(v) = self.interp.global.get(full) {
            return self.define_global(&bind, v, false);
        }
        if let Some(env) = self.interp.modules.get(full) {
            return self.define_global(&bind, Value::Module(env.clone()), false);
        }
        use std::path::Path;
        let base_dir = self.interp.file_dir();
        let dir = Path::new(&base_dir);
        let path = dir.join(full.replace('.', "/")).with_extension("us");
        if path.exists() {
            let source = std::fs::read_to_string(&path)
                .map_err(|e| rt(format!("cannot read module `{}`: {}", full, e)))?;
            let program = crate::parser::parse(&source, &path.to_string_lossy())?;
            let module = crate::compile::compile_program(&program)?;
            // The module runs in a scope nested inside the global one, so it
            // sees the builtins; that scope is exactly what the module exports.
            let mut interp = self.interp.fork_named(full);
            interp.file = path.to_string_lossy().to_string();
            let mut vm = Vm {
                interp,
                module: module.linked(),
                stack: Vec::new(),
                frames: Vec::new(),
            };
            *vm.interp.vm_module.borrow_mut() = Some(vm.module.clone());
            // The module's functions resolve their globals in the module's own
            // scope, which is also exactly what the module exports. The module
            // is retained for as long as that scope, because its functions
            // point back at it.
            let env = vm.interp.global.clone();
            for f in vm.module.funcs.iter() {
                f.set_scope(env.clone());
            }
            self.interp.retain_module(&env, vm.module.clone());
            vm.run_script()?;
            self.interp.modules.insert(full.to_string(), env.clone());
            return self.define_global(&bind, Value::Module(env), false);
        }
        Err(rt(format!(
            "module `{}` not found (Phase 1 provides: fs, json, math, strings, time, os, process, Buffer, Bytes)",
            full
        )))
    }

    // ---------------- dispatcher ----------------

    fn step(&mut self) -> RtResult<()> {
        let op = match self.current_op()? {
            Some(o) => o,
            None => return Ok(()),
        };
        match op {
            Op::PushConst(i) => {
                let v = match self.frames.last() {
                    Some(f) => f.func.chunk.consts[i as usize].clone(),
                    None => self.module.consts[i as usize].clone(),
                };
                self.stack.push(v);
                Ok(())
            }
            Op::PushNil => {
                self.stack.push(Value::Nil);
                Ok(())
            }
            Op::PushTrue => {
                self.stack.push(Value::Bool(true));
                Ok(())
            }
            Op::PushFalse => {
                self.stack.push(Value::Bool(false));
                Ok(())
            }
            Op::PushInt(n) => {
                self.stack.push(Value::Int(n));
                Ok(())
            }
            Op::GetGlobal(i) => {
                let name = self.const_str(i);
                let v = self.lookup_global(&name)?;
                self.stack.push(v);
                Ok(())
            }
            Op::SetGlobal(i) => {
                let name = self.const_str(i);
                let v = self.peek().clone();
                self.assign_global(&name, v)
            }
            Op::DefineGlobal(i, mutable) => {
                let name = self.const_str(i);
                let v = self.pop();
                self.define_global(&name, v, mutable)
            }
            Op::GetLocal(s) => {
                let (base, len) = (self.frames.last().unwrap().base, self.stack.len());
                let idx = base + s as usize;
                if idx >= len {
                    return Err(rt(format!(
                        "internal: local slot {} out of range (base {}, depth {})",
                        s, base, len
                    )));
                }
                let v = self.stack[idx].clone();
                self.stack.push(v);
                Ok(())
            }
            Op::SetLocal(s) => {
                // A local's value is the stack top when it is stored. If the
                // slot already *is* the top (the usual `let x = v` shape) this
                // is a no-op; otherwise the value is moved down into its slot,
                // consuming the temporaries it was built from (`i = i + 1`).
                let base = self.frames.last().unwrap().base;
                let idx = base + s as usize;
                let len = self.stack.len();
                if len == 0 || idx > len - 1 {
                    return Err(rt(format!(
                        "internal: local slot {} is above the stack top (base {}, depth {})",
                        s, base, len
                    )));
                }
                if idx < len - 1 {
                    let v = self.pop();
                    self.stack[idx] = v;
                }
                Ok(())
            }
            Op::MoveDown(s) => {
                let idx = self.frames.last().unwrap().base + s as usize;
                if self.stack.len() <= idx {
                    return Err(rt("internal: move_down below the stack top"));
                }
                let v = self.stack.pop().unwrap();
                self.stack.insert(idx, v);
                Ok(())
            }
            Op::GetUpvalue(u) => {
                let f = self.frames.last().unwrap();
                let v = f.func.upvalues.borrow()[u as usize].clone();
                self.stack.push(v);
                Ok(())
            }
            Op::SetUpvalue(u) => {
                let v = self.peek().clone();
                let f = self.frames.last().unwrap();
                f.func.upvalues.borrow_mut()[u as usize] = v;
                Ok(())
            }
            Op::Pop => {
                self.pop();
                Ok(())
            }
            Op::Add => self.binop(ops_add),
            Op::Sub => self.binop(|l, r| ops_num(l, r, |a, b| a - b, |a, b| a - b)),
            Op::Mul => {
                self.binop(|l, r| ops_num(l, r, |a, b| a.checked_mul(b).unwrap_or(0), |a, b| a * b))
            }
            Op::Div => self.binop(|l, r| {
                if is_zero(r) {
                    Err(rt("division by zero"))
                } else {
                    ops_num(l, r, |a, b| a.wrapping_div(b), |a, b| a / b)
                }
            }),
            Op::Mod => self.binop(|l, r| {
                if is_zero(r) {
                    Err(rt("modulo by zero"))
                } else {
                    ops_num(l, r, |a, b| a.wrapping_rem(b), |a, b| a % b)
                }
            }),
            Op::Neg => {
                let l = self.pop();
                match l {
                    Value::Int(i) => {
                        self.stack.push(Value::Int(i.wrapping_neg()));
                        Ok(())
                    }
                    Value::Float(f) => {
                        self.stack.push(Value::Float(-f));
                        Ok(())
                    }
                    other => Err(rt(format!("cannot negate `{}`", other.type_name()))),
                }
            }
            Op::Not => {
                let l = self.pop();
                self.stack.push(Value::Bool(!l.is_truthy()));
                Ok(())
            }
            Op::Truthy => {
                let l = self.pop();
                self.stack.push(Value::Bool(l.is_truthy()));
                Ok(())
            }
            Op::Eq => {
                let (l, r) = self.pop2();
                self.stack.push(Value::Bool(values_equal(&l, &r)));
                Ok(())
            }
            Op::Ne => {
                let (l, r) = self.pop2();
                self.stack.push(Value::Bool(!values_equal(&l, &r)));
                Ok(())
            }
            Op::Lt => self.cmp(CmpOp::Lt),
            Op::Le => self.cmp(CmpOp::Le),
            Op::Gt => self.cmp(CmpOp::Gt),
            Op::Ge => self.cmp(CmpOp::Ge),
            Op::Jump(t) => {
                self.frames.last_mut().unwrap().ip = t as usize;
                Ok(())
            }
            Op::JumpIfFalse(t) => {
                if !self.peek().is_truthy() {
                    self.frames.last_mut().unwrap().ip = t as usize;
                }
                Ok(())
            }
            Op::JumpIfTrue(t) => {
                if self.peek().is_truthy() {
                    self.frames.last_mut().unwrap().ip = t as usize;
                }
                Ok(())
            }
            Op::Loop(t) => {
                self.frames.last_mut().unwrap().ip = t as usize;
                Ok(())
            }
            Op::Call(argc, names) => {
                let argc = argc as usize;
                if self.stack.len() < 1 + argc {
                    return Err(rt("internal: stack underflow in call"));
                }
                let ret_to = self.stack.len() - 1 - argc;
                let callee = self.stack[self.stack.len() - 1 - argc].clone();
                let mut rev = Vec::with_capacity(argc);
                for _ in 0..argc {
                    rev.push(self.pop());
                }
                rev.reverse();
                self.stack.truncate(ret_to); // callee slot
                let args = self.args_from_names(&names, rev);
                let v = self.call_value(&callee, args, ret_to)?;
                self.stack.push(v);
                Ok(())
            }
            Op::MethodCall(argc, name_i, names) => {
                let mname = self.const_str(name_i);
                let argc = argc as usize;
                if self.stack.len() < 1 + argc {
                    return Err(rt("internal: stack underflow in method call"));
                }
                let ret_to = self.stack.len() - 1 - argc;
                let mut rev = Vec::with_capacity(argc);
                for _ in 0..argc {
                    rev.push(self.pop());
                }
                rev.reverse();
                let base = self.pop();
                let args = self.args_from_names(&names, rev);
                let v = self.dispatch_call(base, &mname, args, ret_to)?;
                self.stack.push(v);
                Ok(())
            }
            Op::Closure(idx, caps) => {
                let (upvs, name, chunk, params, nlocals) = {
                    let f = self.frames.last().unwrap();
                    let mut upvs = Vec::with_capacity(caps.len());
                    for cap in &caps {
                        match cap {
                            Cap::Local(s) => upvs.push(self.stack[f.base + *s as usize].clone()),
                            Cap::Upvalue(u) => {
                                upvs.push(f.func.upvalues.borrow()[*u as usize].clone())
                            }
                        }
                    }
                    let tpl = &self.module.funcs[idx as usize];
                    (
                        upvs,
                        tpl.name.clone(),
                        tpl.chunk.clone(),
                        tpl.params.clone(),
                        tpl.nlocals,
                    )
                };
                let cf = CompiledFn {
                    chunk,
                    params,
                    nlocals,
                    name,
                    upvalues: Rc::new(RefCell::new(upvs)),
                    // A closure belongs to the module (and so the scope) it
                    // was created in.
                    module: RefCell::new(Rc::downgrade(&self.module)),
                    scope: RefCell::new(Some(self.interp.global.clone())),
                };
                self.stack.push(Value::Function(Rc::new(Function {
                    kind: FuncKind::Bytecode(Rc::new(cf)),
                    name: self.module.funcs[idx as usize].name.clone(),
                })));
                Ok(())
            }
            Op::Return => {
                if self.frames.last().unwrap().is_script {
                    // `return` at script top level ends the script.
                    self.frames.clear();
                    self.stack.clear();
                    return Ok(());
                }
                let ret_to = self.frames.last().unwrap().ret_to;
                let ret = self.pop();
                self.stack.truncate(ret_to);
                self.frames.pop();
                self.stack.push(ret);
                Ok(())
            }
            Op::MakeArray(n) => {
                let mut vals = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    vals.push(self.pop());
                }
                vals.reverse();
                self.stack.push(Value::Array(Rc::new(RefCell::new(vals))));
                Ok(())
            }
            Op::MakeStruct(ty_i, names) => {
                let ty = self.const_str(ty_i);
                let mut vals = Vec::with_capacity(names.len());
                for _ in 0..names.len() {
                    vals.push(self.pop());
                }
                vals.reverse();
                let fields = names
                    .iter()
                    .zip(vals)
                    .map(|(n, v)| (self.const_str(*n), v))
                    .collect();
                self.stack
                    .push(Value::Struct(Rc::new(RefCell::new(StructData {
                        name: ty,
                        fields,
                    }))));
                Ok(())
            }
            Op::MakeMap(names) => {
                let mut vals = Vec::with_capacity(names.len());
                for _ in 0..names.len() {
                    vals.push(self.pop());
                }
                vals.reverse();
                let fields = names
                    .iter()
                    .zip(vals)
                    .map(|(n, v)| (self.const_str(*n), v))
                    .collect();
                self.stack.push(Value::Map(Rc::new(RefCell::new(fields))));
                Ok(())
            }
            Op::MakeEnum(ty_i, variant_i) => {
                let payload = self.pop();
                let t = ty_i.map(|i| self.const_str(i));
                let v = self.const_str(variant_i);
                self.stack.push(Value::Enum {
                    ty: t,
                    variant: v,
                    payload: Some(Box::new(payload)),
                });
                Ok(())
            }
            Op::MakeEnumUnit(ty_i, variant_i) => {
                let t = ty_i.map(|i| self.const_str(i));
                let v = self.const_str(variant_i);
                self.stack.push(Value::Enum {
                    ty: t,
                    variant: v,
                    payload: None,
                });
                Ok(())
            }
            Op::IndexGet => {
                let idx = self.pop();
                let base = self.pop();
                let v = run_er(self.interp.index_value(base, idx))?;
                self.stack.push(v);
                Ok(())
            }
            Op::IndexSet => {
                let idx = self.pop();
                let base = self.pop();
                let v = self.pop();
                let res = assign_index(base, idx, v.clone());
                match res {
                    Ok(vv) => {
                        self.stack.push(vv);
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
            Op::MemberGet(i) => {
                let base = self.pop();
                let name = self.const_str(i);
                let v = run_er(self.interp.read_member(base, &name))?;
                self.stack.push(v);
                Ok(())
            }
            Op::MemberSet(i) => {
                let base = self.pop();
                let name = self.const_str(i);
                let v = self.pop();
                let res = assign_member(base, &name, v.clone());
                match res {
                    Ok(vv) => {
                        self.stack.push(vv);
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
            Op::Propagate => {
                let v = self.pop();
                match v {
                    Value::Res(Res::Ok(x)) => {
                        self.stack.push(*x);
                        Ok(())
                    }
                    Value::Res(Res::Err(e)) => Err(rt(err_message(&e))),
                    other => Err(rt(format!(
                        "`?` used on `{}`; it only unwraps Result values",
                        other.type_name()
                    ))),
                }
            }
            Op::IterToList => {
                let v = self.pop();
                let items = self.interp.iter_values(v).map_err(|a| match a {
                    Abort::Err(e) => e,
                    _ => rt("internal: control flow escaped the VM"),
                })?;
                self.stack.push(Value::Array(Rc::new(RefCell::new(items))));
                Ok(())
            }
            Op::MakeSome => {
                let v = self.pop();
                self.stack.push(Value::Opt(OptV::Some(Box::new(v))));
                Ok(())
            }
            Op::MakeNone => {
                self.stack.push(Value::Opt(OptV::None));
                Ok(())
            }
            Op::MakeOk => {
                let v = self.pop();
                self.stack.push(Value::Res(Res::Ok(Box::new(v))));
                Ok(())
            }
            Op::MakeErr => {
                let v = self.pop();
                self.stack.push(Value::Res(Res::Err(Box::new(v))));
                Ok(())
            }
            Op::MakeRange => {
                let end = self.pop();
                let start = self.pop();
                let s = as_int_val(&start)?;
                let e = as_int_val(&end)?;
                self.stack.push(Value::Range { start: s, end: e });
                Ok(())
            }
            Op::MatchBind(pid, slots) => {
                let v = self.pop();
                let pat = &self.module.patterns[pid as usize];
                match crate::eval::try_match(pat, &v) {
                    Some(pairs) => {
                        // Bindings are pushed as fresh locals, in the same
                        // traversal order the compiler assigned their slots, so
                        // the arm body can address them with `get_local`.
                        for (i, _slot) in slots.iter().enumerate() {
                            let value = pairs.get(i).map(|(_, v)| v.clone());
                            self.stack.push(value.unwrap_or(Value::Nil));
                        }
                        self.stack.push(Value::Bool(true));
                    }
                    None => self.stack.push(Value::Bool(false)),
                }
                Ok(())
            }
            Op::NoMatch => {
                let v = self.pop();
                Err(rt(format!(
                    "no match arm matched for value `{}`",
                    display(&v)
                )))
            }
            Op::Raise(i) => {
                let msg = self.const_str(i);
                Err(rt(msg))
            }
            Op::Import(i) => {
                let full = self.const_str(i);
                self.import_module(&full)
            }
            Op::Test => Ok(()),
        }
    }

    fn binop(&mut self, f: impl FnOnce(&Value, &Value) -> RtResult<Value>) -> RtResult<()> {
        let (l, r) = self.pop2();
        let v = f(&l, &r)?;
        self.stack.push(v);
        Ok(())
    }

    fn cmp(&mut self, op: CmpOp) -> RtResult<()> {
        let (l, r) = self.pop2();
        let o = values_cmp(&l, &r).ok_or_else(|| {
            rt(format!(
                "cannot order `{}` and `{}`",
                l.type_name(),
                r.type_name()
            ))
        })?;
        let b = match op {
            CmpOp::Lt => o == std::cmp::Ordering::Less,
            CmpOp::Le => o == std::cmp::Ordering::Less || o == std::cmp::Ordering::Equal,
            CmpOp::Gt => o == std::cmp::Ordering::Greater,
            CmpOp::Ge => o == std::cmp::Ordering::Greater || o == std::cmp::Ordering::Equal,
        };
        self.stack.push(Value::Bool(b));
        Ok(())
    }

    // ---------------- calls ----------------

    fn call_value(&mut self, callee: &Value, args: Vec<Arg>, ret_to: usize) -> RtResult<Value> {
        match callee {
            Value::Function(f) => match &f.kind {
                FuncKind::Builtin(name) => {
                    crate::builtins::call_builtin(name, &mut self.interp, args)
                }
                FuncKind::Bytecode(cf) => {
                    let callee_module = cf.module();
                    match callee_module {
                        // Same module: run it on this VM, keeping the caller's
                        // operand stack and frame.
                        Some(m) if Rc::ptr_eq(&m, &self.module) => {
                            self.call_bytecode(cf, args, ret_to)
                        }
                        // A function from an imported module indexes its own
                        // module's tables, so it runs on a forked VM carrying
                        // that module and the scope its globals live in.
                        other => self.call_foreign(cf, args, other),
                    }
                }
                FuncKind::Closure(_) => Err(rt(
                    "cannot call a tree-walking closure from the bytecode VM",
                )),
            },
            Value::Module(m) => Err(rt(format!("module `{}` is not callable", m.name()))),
            role => Err(rt(format!("`{}` is not callable", role.type_name()))),
        }
    }

    /// Call a compiled function that belongs to a different module. It runs on
    /// a forked VM carrying that module and the scope its globals live in, so
    /// the callee sees its own module's bindings (and this one's output).
    fn call_foreign(
        &mut self,
        f: &Rc<CompiledFn>,
        args: Vec<Arg>,
        module: Option<Rc<Module>>,
    ) -> RtResult<Value> {
        let module = match module {
            Some(m) => m,
            // No back-pointer (a hand-built module): fall back to this VM.
            None => return self.call_bytecode(f, args, self.stack.len()),
        };
        let mut interp = self.interp.fork();
        if let Some(scope) = f.scope() {
            interp.global = scope;
        }
        *interp.vm_module.borrow_mut() = Some(module.clone());
        let mut vm = Vm {
            interp,
            module,
            stack: Vec::new(),
            frames: Vec::new(),
        };
        vm.call_bytecode(f, args, 0)
    }

    fn call_bytecode(
        &mut self,
        f: &Rc<CompiledFn>,
        args: Vec<Arg>,
        ret_to: usize,
    ) -> RtResult<Value> {
        let mut positional = Vec::new();
        let mut named: HashMap<String, Value> = HashMap::new();
        for (n, v) in args {
            match n {
                Some(n) => {
                    named.insert(n, v);
                }
                None => positional.push(v),
            }
        }
        let fname = f.name.as_deref().unwrap_or("<anonymous>");
        if positional.len() > f.params.len() {
            return Err(rt(format!(
                "too many arguments to function `{}` (got {}, expected {})",
                fname,
                positional.len(),
                f.params.len()
            )));
        }
        let mut resolved = Vec::with_capacity(f.params.len());
        for (i, p) in f.params.iter().enumerate() {
            let value = if i < positional.len() {
                positional[i].clone()
            } else if let Some(v) = named.remove(p) {
                v
            } else {
                return Err(rt(format!(
                    "missing argument `{}` in call to `{}`",
                    p, fname
                )));
            };
            resolved.push(value);
        }
        if let Some(extra) = named.keys().next() {
            return Err(rt(format!(
                "unknown argument `{}` in call to `{}`",
                extra, fname
            )));
        }

        let base = self.stack.len();
        for v in resolved {
            self.stack.push(v);
        }
        let depth = self.frames.len();
        self.frames.push(Frame {
            func: f.clone(),
            ip: 0,
            base,
            ret_to,
            is_script: false,
        });
        while self.frames.len() > depth {
            self.step()?;
        }
        Ok(self.pop())
    }

    /// `base.name(args)` — mirrors `eval::dispatch_call`.
    fn dispatch_call(
        &mut self,
        base: Value,
        name: &str,
        args: Vec<Arg>,
        ret_to: usize,
    ) -> RtResult<Value> {
        match &base {
            Value::Map(m) => {
                if m.borrow().iter().any(|(k, _)| k == name) {
                    let member = run_er(self.interp.read_member(base.clone(), name))?;
                    return self.call_value(&member, args, ret_to);
                }
                crate::builtins::call_method(&base, name, &mut self.interp, args)
            }
            Value::Struct(s) => {
                let field = s
                    .borrow()
                    .fields
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
                    .ok_or_else(|| rt(format!("struct has no field `{}`", name)))?;
                self.call_value(&field, args, ret_to)
            }
            Value::Module(m) => {
                let member = m
                    .get(name)
                    .ok_or_else(|| rt(format!("module `{}` has no member `{}`", m.name(), name)))?;
                self.call_value(&member, args, ret_to)
            }
            Value::TypeInfo {
                name: ty,
                kind: TypeKind::Enum,
            } => {
                if args.len() > 1 {
                    return Err(rt(format!(
                        "enum variant `{}.{}` takes at most one payload",
                        ty, name
                    )));
                }
                let payload = args.into_iter().next().map(|(_, v)| Box::new(v));
                Ok(Value::Enum {
                    ty: Some(ty.clone()),
                    variant: name.to_string(),
                    payload,
                })
            }
            Value::TypeInfo {
                name: ty,
                kind: TypeKind::Struct,
            } => Err(rt(format!(
                "`{}` is a struct type; construct values with `{} {{ ... }}`",
                ty, ty
            ))),
            _ => crate::builtins::call_method(&base, name, &mut self.interp, args),
        }
    }
}

// ---------------- numeric helpers ----------------

fn ops_add(l: &Value, r: &Value) -> RtResult<Value> {
    match (l, r) {
        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_add(*b))),
        (Value::Int(a), Value::Float(b)) => Ok(Value::Float(*a as f64 + b)),
        (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a + *b as f64)),
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
        _ => Ok(Value::Str(Rc::from(format!(
            "{}{}",
            display(l),
            display(r)
        )))),
    }
}

fn ops_num(
    l: &Value,
    r: &Value,
    int_fn: impl Fn(i64, i64) -> i64,
    float_fn: impl Fn(f64, f64) -> f64,
) -> RtResult<Value> {
    match (l, r) {
        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(int_fn(*a, *b))),
        (Value::Int(a), Value::Float(b)) => Ok(Value::Float(float_fn(*a as f64, *b))),
        (Value::Float(a), Value::Int(b)) => Ok(Value::Float(float_fn(*a, *b as f64))),
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(float_fn(*a, *b))),
        _ => Err(rt(format!(
            "cannot apply arithmetic to `{}` and `{}`",
            l.type_name(),
            r.type_name()
        ))),
    }
}

fn is_zero(v: &Value) -> bool {
    matches!(v, Value::Int(0) | Value::Float(0.0))
}

fn as_int_val(v: &Value) -> RtResult<i64> {
    match v {
        Value::Int(i) => Ok(*i),
        other => Err(rt(format!(
            "expected an integer index, found `{}`",
            other.type_name()
        ))),
    }
}

fn assign_index(base: Value, index: Value, value: Value) -> RtResult<Value> {
    match &base {
        Value::Array(a) => {
            let mut a = a.borrow_mut();
            let i = as_int_val(&index)?;
            if i < 0 || i as usize >= a.len() {
                return Err(rt(format!("array index {} out of bounds", i)));
            }
            a[i as usize] = value.clone();
            Ok(value)
        }
        Value::Map(m) => {
            let mut m = m.borrow_mut();
            let key = display(&index);
            if let Some((_, fv)) = m.iter_mut().find(|(k, _)| k == &key) {
                *fv = value.clone();
            } else {
                m.push((key, value.clone()));
            }
            Ok(value)
        }
        Value::Bytes(b) => {
            let mut b = b.as_ref().clone();
            let i = as_int_val(&index)?;
            if i < 0 || i as usize >= b.len() {
                return Err(rt(format!("Bytes index {} out of bounds", i)));
            }
            let byte = as_int_val(&value)? as u8;
            b[i as usize] = byte;
            Ok(Value::Bytes(Rc::new(b)))
        }
        other => Err(rt(format!(
            "cannot index-assign into `{}`",
            other.type_name()
        ))),
    }
}

fn assign_member(base: Value, name: &str, value: Value) -> RtResult<Value> {
    match &base {
        Value::Struct(s) => {
            let mut s = s.borrow_mut();
            if let Some((_, fv)) = s.fields.iter_mut().find(|(k, _)| k == name) {
                *fv = value.clone();
                Ok(value)
            } else {
                Err(rt(format!(
                    "type has no member `{}` (missing field target)",
                    name
                )))
            }
        }
        Value::Map(m) => {
            let mut m = m.borrow_mut();
            if let Some((_, fv)) = m.iter_mut().find(|(k, _)| k == name) {
                *fv = value.clone();
            } else {
                m.push((name.to_string(), value.clone()));
            }
            Ok(value)
        }
        other => Err(rt(format!(
            "cannot assign to member of `{}`",
            other.type_name()
        ))),
    }
}

/// Construct a VM sharing the given output buffer.
pub fn with_out(file: &str, out: Rc<RefCell<Vec<u8>>>) -> Vm {
    Vm {
        interp: Interp::with_out(file, out),
        module: Rc::new(crate::compile::Module {
            script: Rc::new(crate::bytecode::Chunk::new("<script>")),
            funcs: Vec::new(),
            consts: Rc::new(Vec::new()),
            patterns: Vec::new(),
        }),
        stack: Vec::new(),
        frames: Vec::new(),
    }
}

/// Run a `test` block body on the bytecode VM in its own scope, as `us test`
/// does on the tree walker. `parent` supplies the globals, modules and output
/// buffer the body is allowed to see; each call gets a fresh child scope so
/// blocks cannot leak bindings into each other.
pub fn run_test_block(parent: &Interp, body: &ast::Program) -> RtResult<()> {
    let module = crate::compile::compile_program(body)?;
    let module = module.linked();
    let mut interp = parent.fork();
    interp.global = Env::new(Some(parent.global.clone()), Some("<test>".to_string()));
    interp.retain_module(&interp.global.clone(), module.clone());
    *interp.vm_module.borrow_mut() = Some(module.clone());
    let mut vm = Vm {
        interp,
        module,
        stack: Vec::new(),
        frames: Vec::new(),
    };
    for f in vm.module.funcs.iter() {
        f.set_scope(vm.interp.global.clone());
    }
    vm.run_script()
}

/// Run a compiled function called from tree-walking code (a `map` builtin
/// receiving a compiled closure, say) on a forked interpreter. The fork shares
/// this interpreter's globals, modules, output buffer and compiled module, so
/// the callee sees exactly the state the caller sees.
pub fn run_detached(
    parent: &Interp,
    module: &Rc<Module>,
    func: Rc<CompiledFn>,
    args: Vec<Arg>,
) -> crate::eval::EResult<Value> {
    let mut interp = parent.fork();
    if let Some(scope) = func.scope() {
        interp.global = scope;
    }
    let mut vm = Vm {
        interp,
        module: module.clone(),
        stack: Vec::new(),
        frames: Vec::new(),
    };
    vm.call_bytecode(&func, args, 0).map_err(Abort::Err)
}
