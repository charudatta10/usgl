use std::cell::RefCell;
use std::rc::{Rc, Weak};

use crate::ast::*;
use crate::bytecode::{Cap, Chunk, CompiledFn, Op};
use crate::error::{RtResult, UsglError};
use crate::value::{TypeKind, Value};

/// Upper bound on stack slots per function.
const MAX_LOCALS: u16 = 256;

fn err(msg: impl Into<String>) -> UsglError {
    UsglError::rt(format!("compile error: {}", msg.into()), None)
}

/// Scope-tracked stack slot.
struct Local {
    name: String,
    depth: usize,
    slot: u16,
}

struct LoopCtx {
    continue_at: u32,
    breaks: Vec<u32>,
    /// `continue` jumps whose target is not known until the loop's step has
    /// been compiled (a `for` loop emits it after the body).
    continues: Vec<u32>,
    /// Number of local slots live when the loop was entered: `break` and
    /// `continue` unwind everything declared inside the loop body.
    slot_base: u16,
}

/// `continue` target for a loop whose step is compiled after the body.
const PENDING_CONTINUE: u32 = u32::MAX;

struct FnCtx {
    name: Option<String>,
    ops: Vec<Op>,
    locals: Vec<Local>,
    upvalues: Vec<String>,
    upvalue_caps: Vec<Cap>,
    next_slot: u16,
    /// High-water mark of `next_slot`; this is the frame's slot count. Scopes
    /// reclaim slots on exit, so the peak is not the final `next_slot`.
    peak_slot: u16,
    depth: usize,
    is_script: bool,
    loops: Vec<LoopCtx>,
    params: Vec<String>,
}

/// A half-built function, materialised into a `CompiledFn` at assembly time.
struct Template {
    name: Option<String>,
    params: Vec<String>,
    ops: Vec<Op>,
    nlocals: u16,
}

/// A compiled USGL module: the script chunk plus every function chunk.
#[derive(Debug, Clone)]
pub struct Module {
    pub script: Rc<Chunk>,
    /// `Closure` operand i -> this function. Index 0 is the script chunk
    /// itself (never routed through `Closure`).
    pub funcs: Vec<Rc<CompiledFn>>,
    pub consts: Rc<Vec<Value>>,
    pub patterns: Vec<Pattern>,
}

pub struct Compiler {
    consts: Vec<Value>,
    names: std::collections::HashMap<String, u32>,
    patterns: Vec<Pattern>,
    fns: Vec<FnCtx>,
    /// Function templates indexed alongside `funcs` (slot i corresponds to
    /// funcs index i).
    templates: Vec<Option<Template>>,
    /// Counter used to name anonymous temporary slots uniquely.
    anon: u32,
}

impl Compiler {
    pub fn new() -> Self {
        Compiler {
            consts: Vec::new(),
            names: std::collections::HashMap::new(),
            patterns: Vec::new(),
            fns: Vec::new(),
            templates: Vec::new(),
            anon: 0,
        }
    }

    pub fn compile(&mut self, program: &Program) -> RtResult<()> {
        // fns[0] is the script chunk.
        self.fns.push(FnCtx {
            name: None,
            ops: Vec::new(),
            locals: Vec::new(),
            upvalues: Vec::new(),
            upvalue_caps: Vec::new(),
            next_slot: 0,
            peak_slot: 0,
            depth: 0,
            is_script: true,
            loops: Vec::new(),
            params: Vec::new(),
        });
        for stmt in &program.stmts {
            self.compile_stmt_drop(stmt)?;
        }
        Ok(())
    }

    /// Assemble the finished module: snapshot the shared constant pool.
    pub fn finish(self) -> RtResult<Module> {
        let consts = Rc::new(self.consts);
        let patterns = self.patterns;
        // `self.fns` is a stack of *active* contexts: after a closure has been
        // compiled its context is popped and lives on in `self.templates`.
        let script_ctx = self.fns.first().ok_or_else(|| err("empty module"))?;
        let mut funcs = Vec::with_capacity(self.templates.len() + 1);
        let script = Rc::new(CompiledFn {
            chunk: Rc::new(Chunk {
                name: "<script>".to_string(),
                ops: script_ctx.ops.clone(),
                consts: consts.clone(),
            }),
            params: Vec::new(),
            nlocals: script_ctx.peak_slot,
            name: None,
            upvalues: Rc::new(RefCell::new(Vec::new())),
            module: RefCell::new(Weak::new()),
            scope: RefCell::new(None),
        });
        let script_chunk = script.chunk.clone();
        funcs.push(script);
        for (i, tpl) in self.templates.iter().enumerate() {
            let tpl = match tpl {
                Some(t) => t,
                None => return Err(err(format!("function #{} was never compiled", i + 1))),
            };
            let label = tpl.name.clone().unwrap_or_else(|| "<fn>".to_string());
            let chunk = Rc::new(Chunk {
                name: label,
                ops: tpl.ops.clone(),
                consts: consts.clone(),
            });
            funcs.push(Rc::new(CompiledFn {
                chunk,
                params: tpl.params.clone(),
                nlocals: tpl.nlocals,
                name: tpl.name.clone(),
                upvalues: Rc::new(RefCell::new(Vec::new())),
                module: RefCell::new(Weak::new()),
                scope: RefCell::new(None),
            }));
        }
        Ok(Module {
            script: script_chunk,
            funcs,
            consts,
            patterns,
        })
    }

    // ---------------- low-level helpers ----------------

    fn current(&self) -> &FnCtx {
        self.fns.last().unwrap()
    }

    fn current_mut(&mut self) -> &mut FnCtx {
        self.fns.last_mut().unwrap()
    }

    fn push(&mut self, op: Op) {
        self.current_mut().ops.push(op);
    }

    fn here(&self) -> u32 {
        self.current().ops.len() as u32
    }

    fn emit_jump(&mut self, op: Op) -> u32 {
        let idx = self.here();
        self.push(op);
        idx
    }

    fn patch(&mut self, idx: u32, to: u32) {
        let ops = &mut self.current_mut().ops;
        ops[idx as usize] = match ops[idx as usize] {
            Op::Jump(_) => Op::Jump(to),
            Op::JumpIfFalse(_) => Op::JumpIfFalse(to),
            Op::JumpIfTrue(_) => Op::JumpIfTrue(to),
            ref other => other.clone(),
        };
    }

    fn const_id(&mut self, v: Value) -> u32 {
        self.consts.push(v);
        (self.consts.len() - 1) as u32
    }

    fn string_const(&mut self, s: &str) -> u32 {
        if let Some(i) = self.names.get(s) {
            return *i;
        }
        let i = self.const_id(Value::Str(Rc::from(s)));
        self.names.insert(s.to_string(), i);
        i
    }

    fn pattern_id(&mut self, p: Pattern) -> u32 {
        self.patterns.push(p);
        (self.patterns.len() - 1) as u32
    }

    // ---------------- scopes & locals ----------------

    fn enter_scope(&mut self) {
        self.current_mut().depth += 1;
    }

    /// Leave a scope. Locals live in consecutive stack slots of the frame, so
    /// leaving pops one slot per local and the next scope reuses them.
    fn leave_scope(&mut self) {
        let mut n = 0u16;
        while let Some(l) = self.current().locals.last() {
            if l.depth != self.current().depth {
                break;
            }
            n += 1;
            self.current_mut().locals.pop();
        }
        for _ in 0..n {
            self.push(Op::Pop);
        }
        self.current_mut().next_slot -= n;
        self.current_mut().depth -= 1;
    }

    fn declare_local(&mut self, name: &str) -> RtResult<u16> {
        let f = self.fns.len() - 1;
        let slot = self.fns[f].next_slot;
        if slot >= MAX_LOCALS {
            return Err(err("too many locals in function"));
        }
        self.fns[f].next_slot += 1;
        if self.fns[f].next_slot > self.fns[f].peak_slot {
            self.fns[f].peak_slot = self.fns[f].next_slot;
        }
        let depth = self.fns[f].depth;
        self.fns[f].locals.push(Local {
            name: name.to_string(),
            depth,
            slot,
        });
        Ok(slot)
    }

    /// Reserve an anonymous temporary tracked in the current scope.
    fn reserve_slot(&mut self) -> RtResult<u16> {
        let n = self.anon;
        self.anon += 1;
        self.declare_local(&format!("\u{1}anon{}", n))
    }

    fn is_script_top(&self) -> bool {
        let f = self.current();
        f.is_script && f.depth == 0
    }

    fn resolve_local(&self, name: &str) -> Option<u16> {
        self.current()
            .locals
            .iter()
            .rev()
            .find(|l| l.name == name)
            .map(|l| l.slot)
    }

    fn add_upvalue(&mut self, name: &str, cap: Cap) -> u8 {
        let f = self.fns.len() - 1;
        if let Some(i) = self.fns[f].upvalue_caps.iter().position(|c| *c == cap) {
            return i as u8;
        }
        self.fns[f].upvalues.push(name.to_string());
        self.fns[f].upvalue_caps.push(cap);
        (self.fns[f].upvalues.len() - 1) as u8
    }

    fn resolve_upvalue(&mut self, name: &str) -> Option<u8> {
        let deepest = self.fns.len().saturating_sub(2);
        for k in (0..=deepest).rev() {
            if let Some(slot) = self.fns[k].locals.iter().find(|l| l.name == name) {
                return Some(self.add_upvalue(name, Cap::Local(slot.slot)));
            }
            for (i, u) in self.fns[k].upvalues.iter().enumerate() {
                if u == name {
                    return Some(self.add_upvalue(name, Cap::Upvalue(i as u8)));
                }
            }
        }
        None
    }

    fn emit_load_name(&mut self, name: &str) {
        if let Some(s) = self.resolve_local(name) {
            self.push(Op::GetLocal(s));
        } else if let Some(u) = self.resolve_upvalue(name) {
            self.push(Op::GetUpvalue(u));
        } else {
            let i = self.string_const(name);
            self.push(Op::GetGlobal(i));
        }
    }

    fn emit_store_name(&mut self, name: &str) {
        if let Some(s) = self.resolve_local(name) {
            self.push(Op::SetLocal(s));
        } else if let Some(u) = self.resolve_upvalue(name) {
            self.push(Op::SetUpvalue(u));
        } else {
            let i = self.string_const(name);
            self.push(Op::SetGlobal(i));
        }
    }

    fn emit_define_global(&mut self, name: &str, mutable: bool) {
        let i = self.string_const(name);
        self.push(Op::DefineGlobal(i, mutable));
    }

    // ---------------- statements ----------------

    fn is_transfer(kind: &StmtKind) -> bool {
        matches!(
            kind,
            StmtKind::Break | StmtKind::Continue | StmtKind::Return(_)
        )
    }

    fn compile_stmt_drop(&mut self, s: &Stmt) -> RtResult<()> {
        let transfer = Self::is_transfer(&s.kind);
        self.compile_stmt_value(s)?;
        if !transfer {
            self.push(Op::Pop);
        }
        Ok(())
    }

    fn compile_stmt_value(&mut self, s: &Stmt) -> RtResult<()> {
        match &s.kind {
            StmtKind::Let {
                name,
                mutable,
                value,
                ..
            } => {
                self.expr(value)?;
                if self.is_script_top() {
                    self.emit_define_global(name, *mutable);
                } else {
                    let slot = self.declare_local(name)?;
                    self.push(Op::SetLocal(slot));
                }
                self.push(Op::PushNil);
                Ok(())
            }
            StmtKind::Expr(e) => self.expr(e),
            StmtKind::Fn {
                name, params, body, ..
            } => {
                let (idx, caps) = self.compile_closure(Some(name), params, None, body)?;
                self.push(Op::Closure(idx, caps));
                if self.is_script_top() {
                    self.emit_define_global(name, false);
                } else {
                    let slot = self.declare_local(name)?;
                    self.push(Op::SetLocal(slot));
                }
                self.push(Op::PushNil);
                Ok(())
            }
            StmtKind::Return(v) => {
                match v {
                    Some(e) => self.expr(e)?,
                    None => self.push(Op::PushNil),
                }
                self.push(Op::Return);
                Ok(())
            }
            StmtKind::If { .. } => self.compile_if_stmt(s),
            StmtKind::While { .. } => self.compile_while(s),
            StmtKind::For { .. } => self.compile_for(s),
            StmtKind::Loop { .. } => self.compile_loop(s),
            StmtKind::Match { .. } => self.compile_match(s),
            StmtKind::Struct { name, .. } => {
                let v = Value::TypeInfo {
                    name: name.clone(),
                    kind: TypeKind::Struct,
                };
                let i = self.const_id(v);
                self.push(Op::PushConst(i));
                self.emit_define_global(name, false);
                self.push(Op::PushNil);
                Ok(())
            }
            StmtKind::Enum { name, .. } => {
                let v = Value::TypeInfo {
                    name: name.clone(),
                    kind: TypeKind::Enum,
                };
                let i = self.const_id(v);
                self.push(Op::PushConst(i));
                self.emit_define_global(name, false);
                self.push(Op::PushNil);
                Ok(())
            }
            StmtKind::Import(parts) => {
                let full = parts.join(".");
                let i = self.string_const(&full);
                self.push(Op::Import(i));
                self.push(Op::PushNil);
                Ok(())
            }
            StmtKind::Test { .. } => {
                self.push(Op::Test);
                self.push(Op::PushNil);
                Ok(())
            }
            StmtKind::Break => {
                if self.current().loops.last().is_some() {
                    self.unwind_loop();
                    let j = self.emit_jump(Op::Jump(0));
                    let f = self.fns.len() - 1;
                    self.fns[f].loops.last_mut().unwrap().breaks.push(j);
                } else {
                    let i = self.string_const("`break` outside of a loop");
                    self.push(Op::Raise(i));
                }
                Ok(())
            }
            StmtKind::Continue => {
                if let Some(loop_ctx) = self.current().loops.last() {
                    let t = loop_ctx.continue_at;
                    let pending = t == PENDING_CONTINUE;
                    self.unwind_loop();
                    if pending {
                        let j = self.emit_jump(Op::Jump(0));
                        let f = self.fns.len() - 1;
                        self.fns[f].loops.last_mut().unwrap().continues.push(j);
                    } else {
                        self.push(Op::Loop(t));
                    }
                } else {
                    let i = self.string_const("`continue` outside of a loop");
                    self.push(Op::Raise(i));
                }
                Ok(())
            }
            StmtKind::Block { body, .. } => self.compile_block_keep(body),
        }
    }

    /// Compile statements inside a fresh scope, leaving the final statement's
    /// value on the stack.
    fn compile_block_keep(&mut self, body: &[Stmt]) -> RtResult<()> {
        self.enter_scope();
        let slot_base = self.current().next_slot;
        if body.is_empty() {
            self.push(Op::PushNil);
        } else {
            for (i, s) in body.iter().enumerate() {
                if i == body.len() - 1 {
                    self.compile_stmt_value(s)?;
                } else {
                    self.compile_stmt_drop(s)?;
                }
            }
        }
        if self.current().next_slot > slot_base {
            // The block value sits on top of the block's own locals; sink it to
            // the block's first slot so leaving the scope can pop the locals.
            self.push(Op::MoveDown(slot_base));
        }
        self.leave_scope();
        Ok(())
    }

    fn compile_block_drop(&mut self, body: &[Stmt]) -> RtResult<()> {
        self.enter_scope();
        for s in body {
            self.compile_stmt_drop(s)?;
        }
        self.leave_scope();
        Ok(())
    }

    fn if_parts<'a>(s: &'a Stmt) -> (&'a Expr, &'a [Stmt], &'a [Stmt]) {
        match &s.kind {
            StmtKind::If { cond, then, alt } => (cond, then, alt),
            _ => unreachable!(),
        }
    }

    fn compile_if_stmt(&mut self, s: &Stmt) -> RtResult<()> {
        let (cond, then, alt) = Self::if_parts(s);
        self.compile_if_branches(cond, then, alt, false)
    }

    fn compile_if_branches(
        &mut self,
        cond: &Expr,
        then: &[Stmt],
        alt: &[Stmt],
        keep: bool,
    ) -> RtResult<()> {
        // The condition value is transient: it is dropped before either branch
        // so branch locals line up with their stack slots.
        self.expr(cond)?;
        let jf = self.emit_jump(Op::JumpIfFalse(0));
        self.push(Op::Pop);
        if keep {
            self.compile_block_keep(then)?;
        } else {
            self.compile_block_drop(then)?;
        }
        let je = self.emit_jump(Op::Jump(0));
        self.patch(jf, self.here());
        self.push(Op::Pop);
        if alt.is_empty() {
            self.push(Op::PushNil);
        } else if keep {
            self.compile_block_keep(alt)?;
        } else {
            self.compile_block_drop(alt)?;
        }
        self.patch(je, self.here());
        Ok(())
    }

    fn compile_while(&mut self, s: &Stmt) -> RtResult<()> {
        let (cond, body) = match &s.kind {
            StmtKind::While { cond, body } => (cond, body),
            _ => unreachable!(),
        };
        let top = self.here();
        self.expr(cond)?;
        let jf = self.emit_jump(Op::JumpIfFalse(0));
        self.push(Op::Pop);
        let slot_base = self.current().next_slot;
        self.open_loop(top, slot_base);
        self.compile_block_drop(body)?;
        self.push(Op::Loop(top));
        // The failed test leaves its condition value on the stack; the exit
        // path jumps straight here to drop it, so `break` must land past it.
        let fail_pop = self.here();
        self.push(Op::Pop);
        let end = self.here();
        self.patch(jf, fail_pop);
        self.close_loop(end);
        self.push(Op::PushNil);
        Ok(())
    }

    fn compile_loop(&mut self, s: &Stmt) -> RtResult<()> {
        let body = match &s.kind {
            StmtKind::Loop { body } => body,
            _ => unreachable!(),
        };
        let top = self.here();
        let slot_base = self.current().next_slot;
        self.open_loop(top, slot_base);
        self.compile_block_drop(body)?;
        self.push(Op::Loop(top));
        let end = self.here();
        self.close_loop(end);
        self.push(Op::PushNil);
        Ok(())
    }

    /// Register the innermost loop, remembering where it started and how many
    /// local slots were live outside it (`break`/`continue` unwind those).
    fn open_loop(&mut self, continue_at: u32, slot_base: u16) {
        let f = self.fns.len() - 1;
        self.fns[f].loops.push(LoopCtx {
            continue_at,
            breaks: Vec::new(),
            continues: Vec::new(),
            slot_base,
        });
    }

    /// Pop the locals declared inside the innermost loop since it was opened.
    fn unwind_loop(&mut self) {
        let f = self.fns.len() - 1;
        let base = self.fns[f].loops.last().map(|l| l.slot_base);
        let here = self.current().next_slot;
        if let Some(base) = base {
            for _ in base..here {
                self.push(Op::Pop);
            }
        }
    }

    /// Point every pending `continue` of the innermost loop at the step it
    /// should re-enter through.
    fn patch_continues(&mut self, target: u32) {
        let f = self.fns.len() - 1;
        let loop_ctx = self.fns[f].loops.last_mut().unwrap();
        loop_ctx.continue_at = target;
        let pending: Vec<u32> = std::mem::take(&mut loop_ctx.continues);
        for c in pending {
            self.patch(c, target);
        }
    }

    fn close_loop(&mut self, end: u32) {
        let f = self.fns.len() - 1;
        let loop_ctx = self.fns[f].loops.pop().unwrap();
        for b in loop_ctx.breaks {
            self.patch(b, end);
        }
        // A `continue` that was never patched (unreachable code) falls out of
        // the loop rather than looping forever.
        for c in loop_ctx.continues {
            self.patch(c, end);
        }
    }

    fn compile_for(&mut self, s: &Stmt) -> RtResult<()> {
        let (name, iter, body) = match &s.kind {
            StmtKind::For { name, iter, body } => (name.clone(), iter, body),
            _ => unreachable!(),
        };
        // The loop's own slots (items, index, variable) live in the statement's
        // scope so leaving it releases them.
        self.enter_scope();
        let items_slot = self.reserve_slot()?;
        let idx_slot = self.reserve_slot()?;
        let len_id = self.string_const("length");
        let var_slot = self.declare_local(&name)?;

        self.expr(iter)?;
        self.push(Op::IterToList);
        self.push(Op::SetLocal(items_slot));

        self.push(Op::PushInt(0));
        self.push(Op::SetLocal(idx_slot));

        let top = self.here();
        self.push(Op::GetLocal(idx_slot));
        self.push(Op::GetLocal(items_slot));
        self.push(Op::MemberGet(len_id));
        self.push(Op::Lt);
        let jf = self.emit_jump(Op::JumpIfFalse(0));
        self.push(Op::Pop); // transient condition

        self.push(Op::GetLocal(items_slot));
        self.push(Op::GetLocal(idx_slot));
        self.push(Op::IndexGet);
        self.push(Op::SetLocal(var_slot));

        // The step is compiled after the body, so `continue` gets patched onto
        // it once it exists: jumping to the top would re-test without
        // advancing the index.
        self.open_loop(PENDING_CONTINUE, self.current().next_slot);
        self.compile_block_drop(body)?;
        let step = self.here();
        self.push(Op::GetLocal(idx_slot));
        self.push(Op::PushInt(1));
        self.push(Op::Add);
        self.push(Op::SetLocal(idx_slot));
        self.patch_continues(step);
        self.push(Op::Loop(top));
        // The failed test leaves its condition value on the stack; the exit
        // path jumps straight here to drop it, so `break` must land past it.
        let fail_pop = self.here();
        self.push(Op::Pop);
        let end = self.here();
        self.patch(jf, fail_pop);
        self.close_loop(end);
        self.leave_scope();
        self.push(Op::PushNil);
        Ok(())
    }

    fn compile_match(&mut self, s: &Stmt) -> RtResult<()> {
        let (mexpr, arms) = match &s.kind {
            StmtKind::Match { expr, arms } => (expr, arms),
            _ => unreachable!(),
        };
        let mv_slot = self.reserve_slot()?;
        self.expr(mexpr)?;
        self.push(Op::SetLocal(mv_slot));

        let mut end_jumps = Vec::new();
        for arm in arms {
            self.push(Op::GetLocal(mv_slot));
            // Each arm owns a scope: the pattern bindings become locals that
            // are popped when the arm ends.
            self.enter_scope();
            let bind_slots = self.collect_bind_slots(&arm.pat)?;
            let pid = self.pattern_id(arm.pat.clone());
            self.push(Op::MatchBind(pid, bind_slots));
            let jn = self.emit_jump(Op::JumpIfFalse(0));
            self.push(Op::Pop); // discard the true flag
            self.compile_block_drop(&arm.body)?;
            self.leave_scope(); // discard the bindings
            end_jumps.push(self.emit_jump(Op::Jump(0)));
            self.patch(jn, self.here());
            self.push(Op::Pop); // discard the false flag
        }
        self.push(Op::GetLocal(mv_slot));
        self.push(Op::NoMatch);
        // A matching arm jumps here, so give the statement a value.
        self.push(Op::PushNil);
        for j in end_jumps {
            self.patch(j, self.here());
        }
        Ok(())
    }

    /// Reserve a local slot per pattern binding (traversal order matches
    /// `eval::try_match`).
    fn collect_bind_slots(&mut self, pat: &Pattern) -> RtResult<Vec<u16>> {
        fn walk(c: &mut Compiler, p: &Pattern, out: &mut Vec<u16>) -> RtResult<()> {
            match p {
                Pattern::Bind(name) => {
                    let slot = c.declare_local(name)?;
                    out.push(slot);
                }
                Pattern::Variant { inner, .. } => {
                    if let Some(inner) = inner {
                        walk(c, inner, out)?;
                    }
                }
                Pattern::Wild | Pattern::Lit(_) => {}
            }
            Ok(())
        }
        let mut out = Vec::new();
        walk(self, pat, &mut out)?;
        Ok(out)
    }

    // ---------------- closures ----------------

    fn compile_closure(
        &mut self,
        name: Option<&str>,
        params: &[Param],
        arrow: Option<&Expr>,
        body: &[Stmt],
    ) -> RtResult<(u32, Vec<Cap>)> {
        let fn_name = name.map(|s| s.to_string());
        self.fns.push(FnCtx {
            name: fn_name.clone(),
            ops: Vec::new(),
            locals: Vec::new(),
            upvalues: Vec::new(),
            upvalue_caps: Vec::new(),
            next_slot: 0,
            peak_slot: 0,
            depth: 0,
            is_script: false,
            loops: Vec::new(),
            params: params.iter().map(|p| p.name.clone()).collect(),
        });
        // `templates[i]` backs `funcs` index i + 1; `self.fns` is a stack of
        // active contexts, so the template list is the stable index source.
        self.templates.push(None);
        let slot = self.templates.len() - 1;
        let idx = (slot + 1) as u32;

        for p in params {
            self.declare_local(&p.name)?;
        }
        if let Some(a) = arrow {
            self.expr(a)?;
            self.push(Op::Return);
        } else {
            self.compile_block_keep(body)?;
            self.push(Op::Return);
        }
        let ctx = self.fns.pop().unwrap();
        let caps = ctx.upvalue_caps.clone();
        let tpl = Template {
            name: ctx.name,
            params: ctx.params,
            ops: ctx.ops,
            nlocals: ctx.peak_slot,
        };
        self.templates[slot] = Some(tpl);
        Ok((idx, caps))
    }

    // ---------------- expressions ----------------

    fn expr(&mut self, e: &Expr) -> RtResult<()> {
        match e {
            Expr::Int(n) => {
                self.push(Op::PushInt(*n));
                Ok(())
            }
            Expr::Float(f) => {
                let i = self.const_id(Value::Float(*f));
                self.push(Op::PushConst(i));
                Ok(())
            }
            Expr::Str(s) => {
                let i = self.string_const(s);
                self.push(Op::PushConst(i));
                Ok(())
            }
            Expr::Char(c) => {
                let i = self.const_id(Value::Char(*c));
                self.push(Op::PushConst(i));
                Ok(())
            }
            Expr::Bool(b) => {
                self.push(if *b { Op::PushTrue } else { Op::PushFalse });
                Ok(())
            }
            Expr::Ident(name) => {
                self.emit_load_name(name);
                Ok(())
            }
            Expr::Unary { op, e } => {
                self.expr(e)?;
                match op {
                    '-' => self.push(Op::Neg),
                    '!' => self.push(Op::Not),
                    _ => return Err(err("unsupported unary operator")),
                }
                Ok(())
            }
            Expr::Binary { op, l, r } => self.binary(*op, l, r),
            Expr::Assign { target, value } => {
                self.expr(value)?;
                match &**target {
                    Expr::Ident(name) => self.emit_store_name(name),
                    Expr::Member { base, name } => {
                        self.expr(base)?;
                        let i = self.string_const(name);
                        self.push(Op::MemberSet(i));
                    }
                    Expr::Index { base, index } => {
                        self.expr(base)?;
                        self.expr(index)?;
                        self.push(Op::IndexSet);
                    }
                    _ => return Err(err("invalid assignment target")),
                }
                Ok(())
            }
            Expr::Call { callee, args, .. } => {
                if let Expr::Member { base, name } = &**callee {
                    self.expr(base)?;
                    let mut names = Vec::with_capacity(args.len());
                    for a in args {
                        self.expr(&a.value)?;
                        names.push(a.name.as_ref().map(|n| self.string_const(n)));
                    }
                    let ni = self.string_const(name);
                    self.push(Op::MethodCall(args.len() as u8, ni, names));
                } else {
                    self.expr(callee)?;
                    let mut names = Vec::with_capacity(args.len());
                    for a in args {
                        self.expr(&a.value)?;
                        names.push(a.name.as_ref().map(|n| self.string_const(n)));
                    }
                    self.push(Op::Call(args.len() as u8, names));
                }
                Ok(())
            }
            Expr::Member { base, name } => {
                self.expr(base)?;
                let i = self.string_const(name);
                self.push(Op::MemberGet(i));
                Ok(())
            }
            Expr::Index { base, index } => {
                self.expr(base)?;
                self.expr(index)?;
                self.push(Op::IndexGet);
                Ok(())
            }
            Expr::ErrProp(inner) => {
                self.expr(inner)?;
                self.push(Op::Propagate);
                Ok(())
            }
            Expr::Array(items) => {
                for it in items {
                    self.expr(it)?;
                }
                self.push(Op::MakeArray(items.len() as u16));
                Ok(())
            }
            Expr::Map(fields) => {
                let mut names = Vec::with_capacity(fields.len());
                for (_, v) in fields {
                    self.expr(v)?;
                }
                for (k, _) in fields {
                    names.push(self.string_const(k));
                }
                self.push(Op::MakeMap(names));
                Ok(())
            }
            Expr::StructLit { ty, fields } => {
                let mut names = Vec::with_capacity(fields.len());
                for (_, v) in fields {
                    self.expr(v)?;
                }
                for (k, _) in fields {
                    names.push(self.string_const(k));
                }
                let tyi = self.string_const(ty);
                self.push(Op::MakeStruct(tyi, names));
                Ok(())
            }
            Expr::Ctor {
                ty,
                variant,
                payload,
            } => {
                let is_ctor =
                    |name: &str| -> bool { matches!(name, "Some" | "None" | "Ok" | "Err") };
                let _ = is_ctor;
                match variant.as_str() {
                    "Some" => {
                        if let Some(p) = payload {
                            self.expr(p)?;
                        } else {
                            self.push(Op::PushNil);
                        }
                        self.push(Op::MakeSome);
                    }
                    "None" => self.push(Op::MakeNone),
                    "Ok" => {
                        if let Some(p) = payload {
                            self.expr(p)?;
                        } else {
                            self.push(Op::PushNil);
                        }
                        self.push(Op::MakeOk);
                    }
                    "Err" => {
                        if let Some(p) = payload {
                            self.expr(p)?;
                        } else {
                            self.push(Op::PushNil);
                        }
                        self.push(Op::MakeErr);
                    }
                    _ => {
                        let tyi = ty.as_ref().map(|t| self.string_const(t));
                        let vi = self.string_const(variant);
                        match payload {
                            Some(p) => {
                                self.expr(p)?;
                                self.push(Op::MakeEnum(tyi, vi));
                            }
                            None => self.push(Op::MakeEnumUnit(tyi, vi)),
                        }
                    }
                }
                Ok(())
            }
            Expr::Range(l, r) => {
                self.expr(l)?;
                self.expr(r)?;
                self.push(Op::MakeRange);
                Ok(())
            }
            Expr::Fn {
                params,
                arrow,
                body,
            } => {
                let (idx, caps) = self.compile_closure(None, params, arrow.as_deref(), body)?;
                self.push(Op::Closure(idx, caps));
                Ok(())
            }
            Expr::If { cond, then, alt } => {
                if contains_break_continue(then) || contains_break_continue(alt) {
                    return Err(err(
                        "`break`/`continue` inside an `if` used as an expression is not supported yet",
                    ));
                }
                self.compile_if_branches(cond, then, alt, true)
            }
            Expr::Await(inner) => self.expr(inner),
        }
    }

    fn binary(&mut self, op: BinOp, l: &Expr, r: &Expr) -> RtResult<()> {
        use BinOp::*;
        match op {
            And => {
                self.expr(l)?;
                let jf = self.emit_jump(Op::JumpIfFalse(0));
                self.push(Op::Pop);
                self.expr(r)?;
                self.push(Op::Truthy);
                let je = self.emit_jump(Op::Jump(0));
                self.patch(jf, self.here());
                self.push(Op::Pop);
                self.push(Op::PushFalse);
                self.patch(je, self.here());
                Ok(())
            }
            Or => {
                self.expr(l)?;
                let jt = self.emit_jump(Op::JumpIfTrue(0));
                self.push(Op::Pop);
                self.expr(r)?;
                self.push(Op::Truthy);
                let je = self.emit_jump(Op::Jump(0));
                self.patch(jt, self.here());
                self.push(Op::Pop);
                self.push(Op::PushTrue);
                self.patch(je, self.here());
                Ok(())
            }
            Add => self.binop(Op::Add, l, r),
            Sub => self.binop(Op::Sub, l, r),
            Mul => self.binop(Op::Mul, l, r),
            Div => self.binop(Op::Div, l, r),
            Mod => self.binop(Op::Mod, l, r),
            Eq => self.binop(Op::Eq, l, r),
            Ne => self.binop(Op::Ne, l, r),
            Lt => self.binop(Op::Lt, l, r),
            Le => self.binop(Op::Le, l, r),
            Gt => self.binop(Op::Gt, l, r),
            Ge => self.binop(Op::Ge, l, r),
        }
    }

    fn binop(&mut self, op: Op, l: &Expr, r: &Expr) -> RtResult<()> {
        self.expr(l)?;
        self.expr(r)?;
        self.push(op);
        Ok(())
    }
}

fn contains_break_continue(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Break | StmtKind::Continue => true,
        StmtKind::While { body, .. }
        | StmtKind::For { body, .. }
        | StmtKind::Loop { body }
        | StmtKind::Block { body, .. }
        | StmtKind::Fn { body, .. }
        | StmtKind::Test { body, .. } => contains_break_continue(body),
        StmtKind::Match { arms, .. } => arms.iter().any(|a| contains_break_continue(&a.body)),
        StmtKind::If { then, alt, .. } => {
            contains_break_continue(then) || contains_break_continue(alt)
        }
        _ => false,
    })
}

impl Module {
    /// Share the module and let every function point back at it, so a function
    /// called from another module can find the tables its own code indexes.
    pub fn linked(self) -> Rc<Module> {
        let m = Rc::new(self);
        for f in m.funcs.iter() {
            f.set_module(&m);
        }
        m
    }
}

/// Compile a program into a `Module`.
pub fn compile_program(program: &Program) -> RtResult<Module> {
    let mut c = Compiler::new();
    c.compile(program)?;
    c.finish()
}

impl Default for Compiler {
    fn default() -> Self {
        Self::new()
    }
}
