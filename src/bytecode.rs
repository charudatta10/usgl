use std::cell::RefCell;
use std::rc::{Rc, Weak};

use crate::value::{display, Value};

/// A single bytecode instruction. Jumps carry absolute indices into the
/// owning `Chunk`'s op vector.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// Push constant pool slot.
    PushConst(u32),
    PushNil,
    PushTrue,
    PushFalse,
    /// Inline small integer literal.
    PushInt(i64),
    /// Resolve a variable: name constant index -> value.
    GetGlobal(u32),
    /// Assign `name = value` (pops value).
    SetGlobal(u32),
    /// Declare `name` (pops value, immutable/error rules applied once). The
    /// flag marks a `var` binding as mutable.
    DefineGlobal(u32, bool),
    GetLocal(u16),
    SetLocal(u16),
    /// Move the stack top down to local slot `s`, shifting the slots it passes
    /// up by one. Used to lift a block's value above its own locals.
    MoveDown(u16),
    GetUpvalue(u8),
    SetUpvalue(u8),
    Pop,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Neg,
    Not,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Truthy,
    Jump(u32),
    /// Jump when the top of the stack is falsy. The tested value is *left on
    /// the stack*; the compiler drops it explicitly.
    JumpIfFalse(u32),
    /// Jump when the top of the stack is truthy (value left on the stack).
    JumpIfTrue(u32),
    Loop(u32),
    /// argc + named-argument name-constant indices (None = positional).
    Call(u8, Vec<Option<u32>>),
    /// receiver.name(args) — receiver sits below the args on the stack.
    MethodCall(u8, u32, Vec<Option<u32>>),
    /// Create a closure from function-template `u32`, capturing the listed
    /// upvalues from the current frame.
    Closure(u32, Vec<Cap>),
    Return,
    MakeArray(u16),
    /// Pops N values; pairs each with the field-name constant in order.
    MakeStruct(u32, Vec<u32>),
    MakeMap(Vec<u32>),
    MakeEnum(Option<u32>, u32),
    /// Generic user-enum variant with no payload (mirrors plain member reads).
    MakeEnumUnit(Option<u32>, u32),
    IndexGet,
    IndexSet,
    MemberGet(u32),
    MemberSet(u32),
    /// `?` unwrap of the top-of-stack Result.
    Propagate,
    /// Pop an iterable, push an Array of its items.
    IterToList,
    MakeSome,
    MakeNone,
    MakeOk,
    MakeErr,
    MakeRange,
    /// Pattern constant + local slots for its bindings. Pops the value;
    /// binds on match; pushes Bool(match).
    MatchBind(u32, Vec<u16>),
    /// Pop the value and raise "no match arm matched for value `..`".
    NoMatch,
    /// Pop a constant string message and raise it as a runtime error.
    Raise(u32),
    /// Resolve a module by its dotted name and bind the last segment as a
    /// global.
    Import(u32),
    /// Trace/statement marker (test bodies are run by the test driver).
    Test,
}

/// A compiled chunk of bytecode. Constant indices address the module-wide
/// pool, shared by every chunk through an `Rc`.
#[derive(Debug, Clone)]
pub struct Chunk {
    pub name: String,
    pub ops: Vec<Op>,
    pub consts: Rc<Vec<Value>>,
}

impl Chunk {
    pub fn new(name: &str) -> Self {
        Chunk {
            name: name.to_string(),
            ops: Vec::new(),
            consts: Rc::new(Vec::new()),
        }
    }
}

/// A compiled (bytecode) function. `upvalues` is a capture-by-value snapshot
/// taken when the closure is created (shared via the cell so assignments from
/// inside a closure are visible to it); each `Closure` instruction produces a
/// fresh instance owning its own cell.
pub struct CompiledFn {
    pub chunk: Rc<Chunk>,
    pub params: Vec<String>,
    pub nlocals: u16,
    pub name: Option<String>,
    pub upvalues: Rc<RefCell<Vec<Value>>>,
    /// The module this function was compiled into. `Closure` and `MatchBind`
    /// index that module's function and pattern tables, so a function called
    /// from another module must run with its own module in scope. Set by
    /// `compile::Module::linked`, which every module goes through.
    pub(crate) module: RefCell<Weak<crate::compile::Module>>,
    /// The scope a function's free globals resolve in: the script's global
    /// environment, or a module's own environment. A function from module `m`
    /// must see `m`'s bindings, not the importing script's.
    pub(crate) scope: RefCell<Option<Rc<crate::env::Env>>>,
}

impl CompiledFn {
    pub fn module(&self) -> Option<Rc<crate::compile::Module>> {
        self.module.borrow().clone().upgrade()
    }

    pub fn scope(&self) -> Option<Rc<crate::env::Env>> {
        self.scope.borrow().clone()
    }

    /// Point this function at the module that owns it (`Module::linked`).
    pub fn set_module(&self, m: &Rc<crate::compile::Module>) {
        *self.module.borrow_mut() = Rc::downgrade(m);
    }

    /// Point this function at the scope its free globals resolve in.
    pub fn set_scope(&self, env: Rc<crate::env::Env>) {
        *self.scope.borrow_mut() = Some(env);
    }
}

// `Env` has no `Debug`, so this one is hand-rolled.
impl std::fmt::Debug for CompiledFn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompiledFn")
            .field("name", &self.name)
            .field("params", &self.params)
            .field("nlocals", &self.nlocals)
            .field("chunk", &self.chunk)
            .finish()
    }
}

/// Describes where a closure should copy one captured value from, relative to
/// the *current* frame: either an enclosing frame's local slot, or an upvalue
/// index of the current frame's own compiled function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Local(u16),
    Upvalue(u8),
}

/// Render instructions with constant operands expanded, for `us compile`.
pub fn disassemble(chunk: &Chunk) -> String {
    let mut out = String::new();
    let name = if chunk.name.is_empty() {
        "<script>".to_string()
    } else {
        chunk.name.clone()
    };
    out.push_str(&format!("== {} ==\n", name));
    for (i, op) in chunk.ops.iter().enumerate() {
        out.push_str(&format!("{:>4}  {}\n", i, fmt_op(chunk, op)));
    }
    out
}

fn fmt_op(chunk: &Chunk, op: &Op) -> String {
    let show = |i: u32| -> String {
        chunk
            .consts
            .get(i as usize)
            .map(display)
            .unwrap_or_else(|| format!("<const {}>", i))
    };
    match op {
        Op::PushConst(i) => format!("push_const    {}", show(*i)),
        Op::PushNil => "push_nil".into(),
        Op::PushTrue => "push_true".into(),
        Op::PushFalse => "push_false".into(),
        Op::PushInt(n) => format!("push_int      {}", n),
        Op::GetGlobal(i) => format!("get_global    {}", show(*i)),
        Op::SetGlobal(i) => format!("set_global    {}", show(*i)),
        Op::DefineGlobal(i, mutable) => {
            if *mutable {
                format!("def_var       {}", show(*i))
            } else {
                format!("def_global    {}", show(*i))
            }
        }
        Op::GetLocal(s) => format!("get_local     {}", s),
        Op::SetLocal(s) => format!("set_local     {}", s),
        Op::MoveDown(s) => format!("move_down     {}", s),
        Op::GetUpvalue(u) => format!("get_upvalue   {}", u),
        Op::SetUpvalue(u) => format!("set_upvalue   {}", u),
        Op::Pop => "pop".into(),
        Op::Add => "add".into(),
        Op::Sub => "sub".into(),
        Op::Mul => "mul".into(),
        Op::Div => "div".into(),
        Op::Mod => "mod".into(),
        Op::Neg => "neg".into(),
        Op::Not => "not".into(),
        Op::Eq => "eq".into(),
        Op::Ne => "ne".into(),
        Op::Lt => "lt".into(),
        Op::Le => "le".into(),
        Op::Gt => "gt".into(),
        Op::Ge => "ge".into(),
        Op::Truthy => "truthy".into(),
        Op::Jump(t) => format!("jump          -> {}", t),
        Op::JumpIfFalse(t) => format!("jump_if_false -> {}", t),
        Op::JumpIfTrue(t) => format!("jump_if_true  -> {}", t),
        Op::Loop(t) => format!("loop          -> {}", t),
        Op::Call(argc, names) => {
            let ns: Vec<String> = names
                .iter()
                .map(|n| match n {
                    Some(i) => format!("{}:", show(*i)),
                    None => "_".into(),
                })
                .collect();
            format!("call          argc={} [{}]", argc, ns.join(" "))
        }
        Op::MethodCall(argc, n, names) => {
            let ns: Vec<String> = names
                .iter()
                .map(|m| match m {
                    Some(i) => format!("{}:", show(*i)),
                    None => "_".into(),
                })
                .collect();
            format!(
                "method_call   {} argc={} [{}]",
                show(*n),
                argc,
                ns.join(" ")
            )
        }
        Op::Closure(idx, caps) => {
            let c: Vec<String> = caps
                .iter()
                .map(|cap| match cap {
                    Cap::Local(s) => format!("local:{}", s),
                    Cap::Upvalue(u) => format!("upvalue:{}", u),
                })
                .collect();
            format!("closure       fn#{} [{}]", idx, c.join(" "))
        }
        Op::Return => "return".into(),
        Op::MakeArray(n) => format!("make_array    {}", n),
        Op::MakeStruct(ty, names) => format!(
            "make_struct   {} [{}]",
            show(*ty),
            names.iter().map(|i| show(*i)).collect::<Vec<_>>().join(" ")
        ),
        Op::MakeMap(names) => format!(
            "make_map      [{}]",
            names.iter().map(|i| show(*i)).collect::<Vec<_>>().join(" ")
        ),
        Op::MakeEnum(ty, v) => match ty {
            Some(t) => format!("make_enum     {}.{}", show(*t), show(*v)),
            None => format!("make_enum     {}", show(*v)),
        },
        Op::MakeEnumUnit(ty, v) => match ty {
            Some(t) => format!("make_enum^    {}.{}", show(*t), show(*v)),
            None => format!("make_enum^    {}", show(*v)),
        },
        Op::IndexGet => "index_get".into(),
        Op::IndexSet => "index_set".into(),
        Op::MemberGet(n) => format!("member_get    {}", show(*n)),
        Op::MemberSet(n) => format!("member_set    {}", show(*n)),
        Op::Propagate => "propagate".into(),
        Op::IterToList => "iter_to_list".into(),
        Op::MakeSome => "make_some".into(),
        Op::MakeNone => "make_none".into(),
        Op::MakeOk => "make_ok".into(),
        Op::MakeErr => "make_err".into(),
        Op::MakeRange => "make_range".into(),
        Op::MatchBind(p, slots) => format!(
            "match_bind    pat#{} [{}]",
            p,
            slots
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        ),
        Op::NoMatch => "no_match".into(),
        Op::Raise(n) => format!("raise         {}", show(*n)),
        Op::Import(n) => format!("import        {}", show(*n)),
        Op::Test => "test".into(),
    }
}
