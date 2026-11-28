use crate::{
    parser::{Expr, Literal, Stmt, StmtKind},
    token::{SourceSpan, TokenKind},
};
use std::{collections::VecDeque, fmt};

const MAGIC: &[u8; 4] = b"HRYK";
const VERSION: u16 = 4;
const MAX_PAYLOAD: usize = 64 * 1024 * 1024;
const MAX_ITEMS: usize = 1_000_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Bytecode {
    pub functions: Vec<FunctionCode>,
    pub constants: Vec<Constant>,
    pub main: usize,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Constant {
    Number(f64),
    String(String),
    Boolean(bool),
    Null,
}
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionCode {
    pub name: String,
    pub params: Vec<String>,
    pub code: Vec<LocatedOp>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct LocatedOp {
    pub op: Op,
    pub line: usize,
    pub column: usize,
    pub start: usize,
    pub end: usize,
    pub source: Option<std::path::PathBuf>,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Constant(usize),
    Load(String),
    Define(String),
    Assign(String),
    SetIndex(String),
    Pop,
    Print,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Negate,
    Not,
    Equal,
    NotEqual,
    Greater,
    GreaterEqual,
    Less,
    LessEqual,
    Jump(usize),
    JumpIfFalse(usize),
    JumpIfTrue(usize),
    Call(usize),
    MakeArray(usize),
    GetIndex,
    Closure { function: usize, name: String },
    EnterScope,
    ExitScope,
    Assert,
    Throw,
    TryBegin { handler: usize, name: String },
    TryEnd,
    Return,
    Halt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    pub message: String,
    pub line: usize,
    pub column: usize,
    pub length: usize,
    pub source: Option<std::path::PathBuf>,
}
impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(source) = &self.source {
            write!(
                f,
                "{}:{}:{}: {}",
                source.display(),
                self.line,
                self.column,
                self.message
            )
        } else {
            write!(f, "{} at {}:{}", self.message, self.line, self.column)
        }
    }
}
impl std::error::Error for CompileError {}

#[derive(Default)]
pub struct Compiler {
    functions: Vec<FunctionCode>,
    constants: Vec<Constant>,
    loops: Vec<(Vec<usize>, Vec<usize>)>,
    loop_try_depth: Vec<usize>,
    loop_scope_depth: Vec<usize>,
    loop_continue_depth: Vec<usize>,
    try_depth: usize,
    scope_depth: usize,
    current_span: SourceSpan,
    current_source: Option<std::path::PathBuf>,
    hidden_counter: usize,
}
impl Compiler {
    pub fn compile(statements: &[Stmt]) -> Result<Bytecode, CompileError> {
        crate::semantic::Analyzer::analyze(statements).map_err(|e| CompileError {
            message: e.message,
            line: e.line,
            column: e.column,
            length: e.length,
            source: e.source,
        })?;
        let mut compiler = Self::default();
        compiler.functions.push(FunctionCode {
            name: "<main>".into(),
            params: vec![],
            code: vec![],
        });
        compiler.compile_block(0, statements)?;
        if let Some(last) = statements.last() {
            compiler.current_span = last.span;
        }
        compiler.emit(
            0,
            Op::Halt,
            statements.last().map_or((1, 1), |s| (s.line, s.column)),
        );
        Ok(Bytecode {
            functions: compiler.functions,
            constants: compiler.constants,
            main: 0,
        })
    }
    fn constant(&mut self, value: Constant) -> usize {
        if let Some(index) = self.constants.iter().position(|old| *old == value) {
            return index;
        }
        let index = self.constants.len();
        self.constants.push(value);
        index
    }
    fn emit_constant(&mut self, function: usize, value: Constant, loc: (usize, usize)) {
        let index = self.constant(value);
        self.emit(function, Op::Constant(index), loc);
    }
    fn emit(&mut self, function: usize, op: Op, loc: (usize, usize)) -> usize {
        let code = &mut self.functions[function].code;
        let index = code.len();
        code.push(LocatedOp {
            op,
            line: loc.0,
            column: loc.1,
            start: self.current_span.start,
            end: self.current_span.end,
            source: self.current_source.clone(),
        });
        index
    }
    fn patch(&mut self, function: usize, at: usize, target: usize) {
        match &mut self.functions[function].code[at].op {
            Op::Jump(to) | Op::JumpIfFalse(to) | Op::JumpIfTrue(to) => *to = target,
            Op::TryBegin { handler, .. } => *handler = target,
            _ => unreachable!(),
        }
    }
    fn compile_block(&mut self, function: usize, statements: &[Stmt]) -> Result<(), CompileError> {
        for stmt in statements {
            self.compile_stmt(function, stmt)?;
        }
        Ok(())
    }
    fn compile_stmt(&mut self, f: usize, s: &Stmt) -> Result<(), CompileError> {
        let previous = self.current_span;
        let previous_source = self.current_source.clone();
        self.current_span = s.span;
        self.current_source.clone_from(&s.source);
        let result = self.compile_stmt_inner(f, s);
        self.current_span = previous;
        self.current_source = previous_source;
        result
    }
    fn compile_stmt_inner(&mut self, f: usize, s: &Stmt) -> Result<(), CompileError> {
        let loc = (s.line, s.column);
        match &s.kind {
            StmtKind::Print(expr) => {
                self.compile_expr(f, expr, loc)?;
                self.emit(f, Op::Print, loc);
            }
            StmtKind::Let(name, value) => {
                if let Some(value) = value {
                    self.compile_expr(f, value, loc)?;
                } else {
                    self.emit_constant(f, Constant::Null, loc);
                }
                self.emit(f, Op::Define(name.clone()), loc);
            }
            StmtKind::Assign(name, value) => {
                self.compile_expr(f, value, loc)?;
                self.emit(f, Op::Assign(name.clone()), loc);
            }
            StmtKind::AssignIndex(name, index, value) => {
                self.compile_expr(f, index, loc)?;
                self.compile_expr(f, value, loc)?;
                self.emit(f, Op::SetIndex(name.clone()), loc);
            }
            StmtKind::Expression(expr) => {
                self.compile_expr(f, expr, loc)?;
                self.emit(f, Op::Pop, loc);
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.compile_expr(f, condition, loc)?;
                let otherwise = self.emit(f, Op::JumpIfFalse(usize::MAX), loc);
                self.emit(f, Op::EnterScope, loc);
                self.scope_depth += 1;
                self.compile_block(f, then_branch)?;
                self.scope_depth -= 1;
                self.emit(f, Op::ExitScope, loc);
                let done = self.emit(f, Op::Jump(usize::MAX), loc);
                self.patch(f, otherwise, self.functions[f].code.len());
                if !else_branch.is_empty() {
                    self.emit(f, Op::EnterScope, loc);
                    self.scope_depth += 1;
                    self.compile_block(f, else_branch)?;
                    self.scope_depth -= 1;
                    self.emit(f, Op::ExitScope, loc);
                }
                self.patch(f, done, self.functions[f].code.len());
            }
            StmtKind::While { condition, body } => {
                let start = self.functions[f].code.len();
                self.compile_expr(f, condition, loc)?;
                let done = self.emit(f, Op::JumpIfFalse(usize::MAX), loc);
                let scope_base = self.scope_depth;
                self.emit(f, Op::EnterScope, loc);
                self.scope_depth += 1;
                self.loops.push((Vec::new(), Vec::new()));
                self.loop_try_depth.push(self.try_depth);
                self.loop_scope_depth.push(scope_base);
                self.loop_continue_depth.push(scope_base + 1);
                self.compile_block(f, body)?;
                let cleanup = self.functions[f].code.len();
                self.scope_depth -= 1;
                self.emit(f, Op::ExitScope, loc);
                self.emit(f, Op::Jump(start), loc);
                let end = self.functions[f].code.len();
                self.patch(f, done, end);
                let (breaks, continues) = self.loops.pop().unwrap();
                self.loop_try_depth.pop();
                self.loop_scope_depth.pop();
                self.loop_continue_depth.pop();
                for jump in breaks {
                    self.patch(f, jump, end);
                }
                for jump in continues {
                    self.patch(f, jump, cleanup);
                }
            }
            StmtKind::For {
                variable,
                start,
                end: limit,
                body,
            } => {
                let base_scope = self.scope_depth;
                self.emit(f, Op::EnterScope, loc);
                self.scope_depth += 1;
                self.compile_expr(f, start, loc)?;
                self.emit(f, Op::Define(variable.clone()), loc);
                let hidden = format!("$hryuk_for_limit_{}", self.hidden_counter);
                self.hidden_counter += 1;
                self.compile_expr(f, limit, loc)?;
                self.emit(f, Op::Define(hidden.clone()), loc);
                let loop_start = self.functions[f].code.len();
                self.emit(f, Op::Load(variable.clone()), loc);
                self.emit(f, Op::Load(hidden), loc);
                self.emit(f, Op::Less, loc);
                let done = self.emit(f, Op::JumpIfFalse(usize::MAX), loc);
                self.emit(f, Op::EnterScope, loc);
                self.scope_depth += 1;
                self.loops.push((Vec::new(), Vec::new()));
                self.loop_try_depth.push(self.try_depth);
                self.loop_scope_depth.push(base_scope);
                self.loop_continue_depth.push(base_scope + 2);
                self.compile_block(f, body)?;
                let cleanup = self.functions[f].code.len();
                self.scope_depth -= 1;
                self.emit(f, Op::ExitScope, loc);
                self.emit(f, Op::Load(variable.clone()), loc);
                self.emit_constant(f, Constant::Number(1.0), loc);
                self.emit(f, Op::Add, loc);
                self.emit(f, Op::Assign(variable.clone()), loc);
                self.emit(f, Op::Jump(loop_start), loc);
                let loop_exit = self.functions[f].code.len();
                self.patch(f, done, loop_exit);
                let (breaks, continues) = self.loops.pop().unwrap();
                self.loop_try_depth.pop();
                self.loop_scope_depth.pop();
                self.loop_continue_depth.pop();
                for jump in breaks {
                    self.patch(f, jump, loop_exit + 1);
                }
                for jump in continues {
                    self.patch(f, jump, cleanup);
                }
                self.emit(f, Op::ExitScope, loc);
                self.scope_depth -= 1;
            }
            StmtKind::ForEach {
                variable,
                iterable,
                body,
            } => {
                let base_scope = self.scope_depth;
                self.emit(f, Op::EnterScope, loc);
                self.scope_depth += 1;
                let array = format!("$hryuk_each_array_{}", self.hidden_counter);
                let index = format!("$hryuk_each_index_{}", self.hidden_counter);
                let length = format!("$hryuk_each_length_{}", self.hidden_counter);
                self.hidden_counter += 1;
                self.compile_expr(f, iterable, loc)?;
                self.emit(f, Op::Define(array.clone()), loc);
                self.emit_constant(f, Constant::Number(0.0), loc);
                self.emit(f, Op::Define(index.clone()), loc);
                self.emit(f, Op::Load("Длина".into()), loc);
                self.emit(f, Op::Load(array.clone()), loc);
                self.emit(f, Op::Call(1), loc);
                self.emit(f, Op::Define(length.clone()), loc);
                self.emit_constant(f, Constant::Null, loc);
                self.emit(f, Op::Define(variable.clone()), loc);
                let loop_start = self.functions[f].code.len();
                self.emit(f, Op::Load(index.clone()), loc);
                self.emit(f, Op::Load(length), loc);
                self.emit(f, Op::Less, loc);
                let done = self.emit(f, Op::JumpIfFalse(usize::MAX), loc);
                self.emit(f, Op::Load(array.clone()), loc);
                self.emit(f, Op::Load(index.clone()), loc);
                self.emit(f, Op::GetIndex, loc);
                self.emit(f, Op::Assign(variable.clone()), loc);
                self.emit(f, Op::EnterScope, loc);
                self.scope_depth += 1;
                self.loops.push((Vec::new(), Vec::new()));
                self.loop_try_depth.push(self.try_depth);
                self.loop_scope_depth.push(base_scope);
                self.loop_continue_depth.push(base_scope + 2);
                self.compile_block(f, body)?;
                let cleanup = self.functions[f].code.len();
                self.scope_depth -= 1;
                self.emit(f, Op::ExitScope, loc);
                self.emit(f, Op::Load(index.clone()), loc);
                self.emit_constant(f, Constant::Number(1.0), loc);
                self.emit(f, Op::Add, loc);
                self.emit(f, Op::Assign(index), loc);
                self.emit(f, Op::Jump(loop_start), loc);
                let loop_exit = self.functions[f].code.len();
                self.patch(f, done, loop_exit);
                let (breaks, continues) = self.loops.pop().unwrap();
                self.loop_try_depth.pop();
                self.loop_scope_depth.pop();
                self.loop_continue_depth.pop();
                for jump in breaks {
                    self.patch(f, jump, loop_exit + 1);
                }
                for jump in continues {
                    self.patch(f, jump, cleanup);
                }
                self.emit(f, Op::ExitScope, loc);
                self.scope_depth -= 1;
            }
            StmtKind::Function { name, params, body } => {
                let child = self.functions.len();
                self.functions.push(FunctionCode {
                    name: name.clone(),
                    params: params.clone(),
                    code: Vec::new(),
                });
                let outer_loops = std::mem::take(&mut self.loops);
                let outer_loop_try_depth = std::mem::take(&mut self.loop_try_depth);
                let outer_loop_scope_depth = std::mem::take(&mut self.loop_scope_depth);
                let outer_loop_continue_depth = std::mem::take(&mut self.loop_continue_depth);
                let outer_try_depth = std::mem::replace(&mut self.try_depth, 0);
                let outer_scope_depth = std::mem::replace(&mut self.scope_depth, 0);
                let result = self.compile_block(child, body);
                self.loops = outer_loops;
                self.loop_try_depth = outer_loop_try_depth;
                self.loop_scope_depth = outer_loop_scope_depth;
                self.loop_continue_depth = outer_loop_continue_depth;
                self.try_depth = outer_try_depth;
                self.scope_depth = outer_scope_depth;
                result?;
                self.emit_constant(child, Constant::Null, loc);
                self.emit(child, Op::Return, loc);
                self.emit(
                    f,
                    Op::Closure {
                        function: child,
                        name: name.clone(),
                    },
                    loc,
                );
            }
            StmtKind::Return(value) => {
                if f == 0 {
                    return Err(self.error("ВЕРНИ недопустим вне функции", loc));
                }
                if let Some(value) = value {
                    self.compile_expr(f, value, loc)?;
                } else {
                    self.emit_constant(f, Constant::Null, loc);
                }
                for _ in 0..self.try_depth {
                    self.emit(f, Op::TryEnd, loc);
                }
                self.emit(f, Op::Return, loc);
            }
            StmtKind::Break | StmtKind::Continue => {
                let loop_try_depth = *self.loop_try_depth.last().unwrap_or(&0);
                for _ in loop_try_depth..self.try_depth {
                    self.emit(f, Op::TryEnd, loc);
                }
                let loop_scope_depth = *self.loop_scope_depth.last().unwrap_or(&self.scope_depth);
                let target_scope = if matches!(&s.kind, StmtKind::Continue) {
                    *self
                        .loop_continue_depth
                        .last()
                        .unwrap_or(&(loop_scope_depth + 1))
                } else {
                    loop_scope_depth
                };
                for _ in target_scope..self.scope_depth {
                    self.emit(f, Op::ExitScope, loc);
                }
                let jump = self.emit(f, Op::Jump(usize::MAX), loc);
                if let Some((breaks, continues)) = self.loops.last_mut() {
                    if matches!(&s.kind, StmtKind::Continue) {
                        continues.push(jump);
                    } else {
                        breaks.push(jump);
                    }
                } else {
                    return Err(self.error("ПРЕРВИ и ПРОДОЛЖАЙ допустимы только внутри цикла", loc));
                }
            }
            StmtKind::Assert(expr) => {
                self.compile_expr(f, expr, loc)?;
                self.emit(f, Op::Assert, loc);
            }
            StmtKind::Throw(expr) => {
                self.compile_expr(f, expr, loc)?;
                self.emit(f, Op::Throw, loc);
            }
            StmtKind::EndProgram => {
                self.emit(f, Op::Halt, loc);
            }
            StmtKind::Import(_) => {
                return Err(self.error("ИМПОРТ не был разрешён загрузчиком модулей", loc));
            }
            StmtKind::Try {
                body,
                name,
                handler,
            } => {
                let begin = self.emit(
                    f,
                    Op::TryBegin {
                        handler: usize::MAX,
                        name: name.clone(),
                    },
                    loc,
                );
                let scope_base = self.scope_depth;
                self.try_depth += 1;
                self.emit(f, Op::EnterScope, loc);
                self.scope_depth += 1;
                self.compile_block(f, body)?;
                self.scope_depth -= 1;
                self.emit(f, Op::ExitScope, loc);
                self.try_depth -= 1;
                self.emit(f, Op::TryEnd, loc);
                let done = self.emit(f, Op::Jump(usize::MAX), loc);
                let catch = self.functions[f].code.len();
                self.patch(f, begin, catch);
                self.scope_depth = scope_base + 1;
                self.compile_block(f, handler)?;
                self.emit(f, Op::ExitScope, loc);
                self.scope_depth = scope_base;
                self.patch(f, done, self.functions[f].code.len());
            }
        }
        Ok(())
    }
    fn compile_expr(
        &mut self,
        f: usize,
        x: &Expr,
        loc: (usize, usize),
    ) -> Result<(), CompileError> {
        if let Expr::Located { expression, span } = x {
            let previous = self.current_span;
            self.current_span = *span;
            let result = self.compile_expr(f, expression, (span.line, span.column));
            self.current_span = previous;
            return result;
        }
        match x {
            Expr::Located { .. } => unreachable!(),
            Expr::Literal(Literal::Number(n)) => {
                let c = self.constant(Constant::Number(*n));
                self.emit(f, Op::Constant(c), loc);
            }
            Expr::Literal(Literal::String(s)) => {
                let c = self.constant(Constant::String(s.clone()));
                self.emit(f, Op::Constant(c), loc);
            }
            Expr::Literal(Literal::Boolean(b)) => {
                let c = self.constant(Constant::Boolean(*b));
                self.emit(f, Op::Constant(c), loc);
            }
            Expr::Literal(Literal::Null) => {
                let c = self.constant(Constant::Null);
                self.emit(f, Op::Constant(c), loc);
            }
            Expr::Variable(name) => {
                self.emit(f, Op::Load(name.clone()), loc);
            }
            Expr::Array(items) => {
                for item in items {
                    self.compile_expr(f, item, loc)?;
                }
                self.emit(f, Op::MakeArray(items.len()), loc);
            }
            Expr::Unary { op, right } => {
                self.compile_expr(f, right, loc)?;
                match op {
                    TokenKind::Minus => {
                        self.emit(f, Op::Negate, loc);
                    }
                    TokenKind::Bang | TokenKind::Not => {
                        self.emit(f, Op::Not, loc);
                    }
                    _ => return Err(self.error("Недопустимая унарная операция", loc)),
                }
            }
            Expr::Binary { left, op, right } if *op == TokenKind::And || *op == TokenKind::Or => {
                self.compile_expr(f, left, loc)?;
                let jump = self.emit(
                    f,
                    if *op == TokenKind::And {
                        Op::JumpIfFalse(usize::MAX)
                    } else {
                        Op::JumpIfTrue(usize::MAX)
                    },
                    loc,
                );
                self.compile_expr(f, right, loc)?;
                self.emit(f, Op::Not, loc);
                self.emit(f, Op::Not, loc);
                let done = self.emit(f, Op::Jump(usize::MAX), loc);
                let short_circuit = self.functions[f].code.len();
                self.emit_constant(f, Constant::Boolean(*op == TokenKind::Or), loc);
                let end = self.functions[f].code.len();
                self.patch(f, jump, short_circuit);
                self.patch(f, done, end);
            }
            Expr::Binary { left, op, right } => {
                self.compile_expr(f, left, loc)?;
                self.compile_expr(f, right, loc)?;
                let op = match op {
                    TokenKind::Plus => Op::Add,
                    TokenKind::Minus => Op::Sub,
                    TokenKind::Star => Op::Mul,
                    TokenKind::Slash => Op::Div,
                    TokenKind::Percent => Op::Mod,
                    TokenKind::EqualEqual => Op::Equal,
                    TokenKind::BangEqual => Op::NotEqual,
                    TokenKind::Greater => Op::Greater,
                    TokenKind::GreaterEqual => Op::GreaterEqual,
                    TokenKind::Less => Op::Less,
                    TokenKind::LessEqual => Op::LessEqual,
                    _ => return Err(self.error("Недопустимая бинарная операция", loc)),
                };
                self.emit(f, op, loc);
            }
            Expr::Call { callee, args } => {
                self.compile_expr(f, callee, loc)?;
                for arg in args {
                    self.compile_expr(f, arg, loc)?;
                }
                let previous_span = self.current_span;
                let call_loc = match callee.as_ref() {
                    Expr::Located { span, .. } => Some(*span),
                    _ => None,
                };
                if let Some(span) = call_loc {
                    self.current_span = span;
                }
                self.emit(
                    f,
                    Op::Call(args.len()),
                    call_loc.map_or(loc, |span| (span.line, span.column)),
                );
                self.current_span = previous_span;
            }
            Expr::Index { array, index } => {
                self.compile_expr(f, array, loc)?;
                self.compile_expr(f, index, loc)?;
                let previous_span = self.current_span;
                let index_span = match array.as_ref() {
                    Expr::Located { span, .. } => Some(*span),
                    _ => None,
                };
                if let Some(span) = index_span {
                    self.current_span = span;
                }
                self.emit(
                    f,
                    Op::GetIndex,
                    index_span.map_or(loc, |span| (span.line, span.column)),
                );
                self.current_span = previous_span;
            }
        }
        Ok(())
    }
    fn error(&self, message: &str, (line, column): (usize, usize)) -> CompileError {
        CompileError {
            message: message.into(),
            line,
            column,
            length: 1,
            source: self.current_source.clone(),
        }
    }
}

impl Bytecode {
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        let mut p = Vec::new();
        put_u32(&mut p, self.main as u32);
        put_u32(&mut p, self.constants.len() as u32);
        for constant in &self.constants {
            put_constant(&mut p, constant)?;
        }
        put_u32(&mut p, self.functions.len() as u32);
        for f in &self.functions {
            put_string(&mut p, &f.name)?;
            put_u32(&mut p, f.params.len() as u32);
            for param in &f.params {
                put_string(&mut p, param)?;
            }
            put_u32(&mut p, f.code.len() as u32);
            for located in &f.code {
                put_op(&mut p, &located.op)?;
                put_u32(&mut p, located.line as u32);
                put_u32(&mut p, located.column as u32);
                put_u32(&mut p, located.start as u32);
                put_u32(&mut p, located.end as u32);
                if let Some(source) = &located.source {
                    p.push(1);
                    put_string(&mut p, &source.to_string_lossy())?;
                } else {
                    p.push(0);
                }
            }
        }
        if p.len() > MAX_PAYLOAD {
            return Err("Байткод превышает допустимый размер".into());
        }
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(p.len() as u64).to_le_bytes());
        out.extend(p);
        Ok(out)
    }
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 16 || &bytes[..4] != MAGIC {
            return Err("Неверный заголовок HRYUK bytecode".into());
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != VERSION {
            return Err(format!("Неподдерживаемая версия байткода: {version}"));
        }
        if u16::from_le_bytes([bytes[6], bytes[7]]) != 0 {
            return Err("Неизвестные флаги формата байткода".into());
        }
        let size = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
        if size > MAX_PAYLOAD as u64 || bytes.len() != size as usize + 16 {
            return Err("Некорректная длина байткода".into());
        }
        let mut r = Reader {
            data: &bytes[16..],
            at: 0,
        };
        let main = r.u32()? as usize;
        let constants_count = r.count()?;
        let mut constants = Vec::with_capacity(constants_count);
        for _ in 0..constants_count {
            constants.push(r.constant()?);
        }
        let count = r.count()?;
        if count == 0 || main >= count {
            return Err("Некорректный индекс главной функции".into());
        }
        let mut functions = Vec::with_capacity(count);
        for _ in 0..count {
            let name = r.string()?;
            let params_count = r.count()?;
            let mut params = Vec::with_capacity(params_count);
            for _ in 0..params_count {
                params.push(r.string()?);
            }
            let code_count = r.count()?;
            let mut code = Vec::with_capacity(code_count);
            for _ in 0..code_count {
                let op = r.op()?;
                let line = r.u32()? as usize;
                let column = r.u32()? as usize;
                let start = r.u32()? as usize;
                let end = r.u32()? as usize;
                let source = match r.u8()? {
                    0 => None,
                    1 => Some(std::path::PathBuf::from(r.string()?)),
                    _ => return Err("Некорректный тег пути исходника".into()),
                };
                if start > end {
                    return Err("Обратный диапазон позиции инструкции".into());
                }
                code.push(LocatedOp {
                    op,
                    line,
                    column,
                    start,
                    end,
                    source,
                });
            }
            functions.push(FunctionCode { name, params, code });
        }
        if r.at != r.data.len() {
            return Err("Лишние данные в байткоде".into());
        }
        validate(&functions)?;
        for f in &functions {
            for item in &f.code {
                if let Op::Constant(i) = item.op
                    && i >= constants.len()
                {
                    return Err("Некорректная ссылка на константу".into());
                }
            }
        }
        Ok(Self {
            functions,
            constants,
            main,
        })
    }
}

fn validate(functions: &[FunctionCode]) -> Result<(), String> {
    for f in functions {
        for item in &f.code {
            match item.op {
                Op::Jump(target) | Op::JumpIfFalse(target) | Op::JumpIfTrue(target)
                    if target >= f.code.len() =>
                {
                    return Err("Переход за пределы функции в байткоде".into());
                }
                Op::Closure { function, .. } if function >= functions.len() => {
                    return Err("Некорректная ссылка на функцию".into());
                }
                Op::TryBegin { handler, .. } if handler >= f.code.len() => {
                    return Err("Некорректная ссылка на обработчик ошибки".into());
                }
                _ => {}
            }
        }
    }
    for function in functions {
        validate_flow(function)?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AbstractHandler {
    target: usize,
    stack: usize,
    scope: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct FlowState {
    stack: usize,
    scope: usize,
    handlers: Vec<AbstractHandler>,
}

fn validate_flow(function: &FunctionCode) -> Result<(), String> {
    if function.code.is_empty() {
        return Err(format!("Пустой код функции '{}'", function.name));
    }
    let mut states = vec![None; function.code.len()];
    let mut work = VecDeque::new();
    states[0] = Some(FlowState {
        stack: 0,
        scope: 0,
        handlers: Vec::new(),
    });
    work.push_back(0);
    while let Some(pc) = work.pop_front() {
        let mut state = states[pc].clone().expect("queued state");
        let op = &function.code[pc].op;
        if !matches!(op, Op::TryBegin { .. } | Op::TryEnd)
            && let Some(handler) = state.handlers.last().cloned()
        {
            let mut caught = state.clone();
            caught.stack = handler.stack;
            caught.scope = handler.scope + 1;
            caught.handlers.pop();
            enqueue(function, handler.target, caught, &mut states, &mut work)?;
        }
        let mut successors = Vec::new();
        let require = |n: usize| {
            if state.stack < n {
                Err(format!(
                    "Недостаточно значений в стеке функции '{}' перед инструкцией {pc}",
                    function.name
                ))
            } else {
                Ok(())
            }
        };
        match op {
            Op::Constant(_) | Op::Load(_) => {
                state.stack += 1;
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Поток управления выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
            }
            Op::Define(_) | Op::Assign(_) | Op::Pop | Op::Print | Op::Assert | Op::Throw => {
                require(1)?;
                state.stack -= 1;
                if !matches!(op, Op::Throw) {
                    if pc + 1 >= function.code.len() {
                        return Err(format!(
                            "Поток управления выходит за конец функции '{}'",
                            function.name
                        ));
                    }
                    successors.push(pc + 1);
                }
            }
            Op::SetIndex(_) => {
                require(2)?;
                state.stack -= 2;
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Запись в массив выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
            }
            Op::Add
            | Op::Sub
            | Op::Mul
            | Op::Div
            | Op::Mod
            | Op::Equal
            | Op::NotEqual
            | Op::Greater
            | Op::GreaterEqual
            | Op::Less
            | Op::LessEqual
            | Op::GetIndex => {
                require(2)?;
                state.stack -= 1;
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Поток управления выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
            }
            Op::Negate | Op::Not => {
                require(1)?;
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Поток управления выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
            }
            Op::Jump(target) => successors.push(*target),
            Op::JumpIfFalse(target) | Op::JumpIfTrue(target) => {
                require(1)?;
                state.stack -= 1;
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Условный переход выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
                successors.push(*target);
            }
            Op::Call(args) => {
                require(args + 1)?;
                state.stack -= args;
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Вызов выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
            }
            Op::MakeArray(count) => {
                require(*count)?;
                state.stack = state.stack - count + 1;
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Создание массива выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
            }
            Op::Closure { .. } => {
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Создание замыкания выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
            }
            Op::EnterScope => {
                state.scope += 1;
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Область выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
            }
            Op::ExitScope => {
                if state.scope == 0 {
                    return Err(format!(
                        "Закрытие отсутствующей области в функции '{}'",
                        function.name
                    ));
                }
                state.scope -= 1;
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Закрытие области выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
            }
            Op::TryBegin { handler, .. } => {
                state.handlers.push(AbstractHandler {
                    target: *handler,
                    stack: state.stack,
                    scope: state.scope,
                });
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Начало try выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
            }
            Op::TryEnd => {
                if state.handlers.pop().is_none() {
                    return Err(format!(
                        "Лишняя инструкция TRY_END в функции '{}'",
                        function.name
                    ));
                }
                if pc + 1 >= function.code.len() {
                    return Err(format!(
                        "Конец try выходит за конец функции '{}'",
                        function.name
                    ));
                }
                successors.push(pc + 1);
            }
            Op::Return => {
                require(1)?;
                if state.stack != 1 {
                    return Err(format!(
                        "Несбалансированный стек перед RETURN в функции '{}'",
                        function.name
                    ));
                }
                if !state.handlers.is_empty() {
                    return Err(format!(
                        "RETURN оставляет активный обработчик в функции '{}'",
                        function.name
                    ));
                }
            }
            Op::Halt => {
                if state.stack != 0 {
                    return Err(format!(
                        "Несбалансированный стек перед HALT в функции '{}'",
                        function.name
                    ));
                }
                if state.scope != 0 || !state.handlers.is_empty() {
                    return Err(format!(
                        "HALT оставляет открытую область или обработчик в функции '{}'",
                        function.name
                    ));
                }
            }
        }
        for next in successors {
            enqueue(function, next, state.clone(), &mut states, &mut work)?;
        }
    }
    validate_dead_stack(function, &states)
}

fn validate_dead_stack(
    function: &FunctionCode,
    reachable: &[Option<FlowState>],
) -> Result<(), String> {
    let len = function.code.len();
    let is_dead = |pc: usize| reachable[pc].is_none();
    let mut predecessors = vec![false; len];
    for (pc, instruction) in function.code.iter().enumerate() {
        if !is_dead(pc) {
            continue;
        }
        let mut successors = Vec::new();
        match &instruction.op {
            Op::Jump(target) => successors.push(*target),
            Op::JumpIfFalse(target) | Op::JumpIfTrue(target) => {
                successors.push(*target);
                if pc + 1 < len {
                    successors.push(pc + 1);
                }
            }
            Op::Return | Op::Halt | Op::Throw => {}
            _ if pc + 1 < len => successors.push(pc + 1),
            _ => {}
        }
        for next in successors {
            if is_dead(next) {
                predecessors[next] = true;
            }
        }
    }
    let mut heights = vec![None; len];
    let mut work = VecDeque::new();
    for root in (0..len).filter(|pc| is_dead(*pc) && !predecessors[*pc]) {
        heights[root] = Some(0usize);
        work.push_back(root);
        drain_dead_stack(function, reachable, &mut heights, &mut work)?;
    }
    while let Some(root) = (0..len).find(|pc| is_dead(*pc) && heights[*pc].is_none()) {
        heights[root] = Some(0);
        work.push_back(root);
        drain_dead_stack(function, reachable, &mut heights, &mut work)?;
    }
    Ok(())
}

fn drain_dead_stack(
    function: &FunctionCode,
    reachable: &[Option<FlowState>],
    heights: &mut [Option<usize>],
    work: &mut VecDeque<usize>,
) -> Result<(), String> {
    let len = function.code.len();
    while let Some(pc) = work.pop_front() {
        let mut height = heights[pc].expect("dead block has an input height");
        let op = &function.code[pc].op;
        let (required, delta) = match op {
            Op::Constant(_) | Op::Load(_) | Op::Closure { .. } => (0, 1isize),
            Op::Define(_) | Op::Assign(_) | Op::Pop | Op::Print | Op::Assert | Op::Throw => (1, -1),
            Op::SetIndex(_) => (2, -2),
            Op::Add
            | Op::Sub
            | Op::Mul
            | Op::Div
            | Op::Mod
            | Op::Equal
            | Op::NotEqual
            | Op::Greater
            | Op::GreaterEqual
            | Op::Less
            | Op::LessEqual
            | Op::GetIndex => (2, -1),
            Op::Negate | Op::Not => (1, 0),
            Op::Jump(_) | Op::EnterScope | Op::ExitScope | Op::TryBegin { .. } | Op::TryEnd => {
                (0, 0)
            }
            Op::JumpIfFalse(_) | Op::JumpIfTrue(_) => (1, -1),
            Op::Call(args) => (args + 1, -(*args as isize)),
            Op::MakeArray(count) => (*count, 1 - *count as isize),
            Op::Return => (1, -1),
            Op::Halt => (0, 0),
        };
        if height < required {
            return Err(format!(
                "Недостаточно значений в стеке функции '{}' перед недостижимой инструкцией {pc}",
                function.name
            ));
        }
        height = height
            .checked_add_signed(delta)
            .ok_or_else(|| format!("Переполнение стека функции '{}'", function.name))?;
        if matches!(op, Op::Return) && height != 0 {
            return Err(format!(
                "Несбалансированный стек перед недостижимым RETURN в функции '{}'",
                function.name
            ));
        }
        if matches!(op, Op::Halt) && height != 0 {
            return Err(format!(
                "Несбалансированный стек перед недостижимым HALT в функции '{}'",
                function.name
            ));
        }
        let mut successors = Vec::new();
        match op {
            Op::Jump(target) => successors.push(*target),
            Op::JumpIfFalse(target) | Op::JumpIfTrue(target) => {
                successors.push(*target);
                if pc + 1 < len {
                    successors.push(pc + 1);
                }
            }
            Op::Return | Op::Halt | Op::Throw => {}
            _ if pc + 1 < len => successors.push(pc + 1),
            _ => {
                return Err(format!(
                    "Недостижимый поток управления выходит за конец функции '{}'",
                    function.name
                ));
            }
        }
        for next in successors {
            if reachable[next].is_some() {
                continue;
            }
            match heights[next] {
                Some(previous) if previous != height => {
                    return Err(format!(
                        "Несогласованный стек перед инструкцией {next} функции '{}'",
                        function.name
                    ));
                }
                Some(_) => {}
                None => {
                    heights[next] = Some(height);
                    work.push_back(next);
                }
            }
        }
    }
    Ok(())
}

fn enqueue(
    function: &FunctionCode,
    pc: usize,
    state: FlowState,
    states: &mut [Option<FlowState>],
    work: &mut VecDeque<usize>,
) -> Result<(), String> {
    let Some(slot) = states.get_mut(pc) else {
        return Err(format!("Переход за пределы функции '{}'", function.name));
    };
    match slot {
        Some(previous) if *previous != state => Err(format!(
            "Несогласованный стек, область видимости или обработчики в функции '{}' перед инструкцией {pc}: {:?} против {:?}",
            function.name, previous, state
        )),
        Some(_) => Ok(()),
        None => {
            *slot = Some(state);
            work.push_back(pc);
            Ok(())
        }
    }
}

pub fn disassemble(bytecode: &Bytecode) -> String {
    let mut out = String::new();
    out.push_str("Constants:\n");
    for (i, c) in bytecode.constants.iter().enumerate() {
        out.push_str(&format!("  {i}: {c:?}\n"));
    }
    for (i, f) in bytecode.functions.iter().enumerate() {
        out.push_str(&format!(
            "Function {i}: {}({})\n",
            f.name,
            f.params.join(", ")
        ));
        for (pc, op) in f.code.iter().enumerate() {
            out.push_str(&format!(
                "{pc:04} {:?} ; {}:{} [{}..{}]{}\n",
                op.op,
                op.line,
                op.column,
                op.start,
                op.end,
                op.source
                    .as_ref()
                    .map_or_else(String::new, |path| format!(" ({})", path.display()))
            ));
        }
    }
    out
}

fn put_u32(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&n.to_le_bytes());
}
fn put_string(out: &mut Vec<u8>, s: &str) -> Result<(), String> {
    if s.len() > u32::MAX as usize {
        return Err("Строка байткода слишком длинная".into());
    }
    put_u32(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
    Ok(())
}
fn put_constant(out: &mut Vec<u8>, c: &Constant) -> Result<(), String> {
    match c {
        Constant::Number(n) => {
            out.push(0);
            out.extend_from_slice(&n.to_le_bytes())
        }
        Constant::String(s) => {
            out.push(1);
            put_string(out, s)?
        }
        Constant::Boolean(v) => {
            out.push(2);
            out.push(*v as u8)
        }
        Constant::Null => out.push(3),
    }
    Ok(())
}
fn put_op(out: &mut Vec<u8>, op: &Op) -> Result<(), String> {
    macro_rules! arg {
        ($id:expr,$v:expr) => {{
            out.push($id);
            put_u32(out, $v as u32)
        }};
    }
    match op {
        Op::Constant(i) => arg!(0, *i),
        Op::Load(s) => {
            out.push(4);
            put_string(out, s)?
        }
        Op::Define(s) => {
            out.push(5);
            put_string(out, s)?
        }
        Op::Assign(s) => {
            out.push(6);
            put_string(out, s)?
        }
        Op::SetIndex(s) => {
            out.push(37);
            put_string(out, s)?;
        }
        Op::Pop => out.push(7),
        Op::Print => out.push(8),
        Op::Add => out.push(9),
        Op::Sub => out.push(10),
        Op::Mul => out.push(11),
        Op::Div => out.push(12),
        Op::Mod => out.push(13),
        Op::Negate => out.push(14),
        Op::Not => out.push(15),
        Op::Equal => out.push(16),
        Op::NotEqual => out.push(17),
        Op::Greater => out.push(18),
        Op::GreaterEqual => out.push(19),
        Op::Less => out.push(20),
        Op::LessEqual => out.push(21),
        Op::Jump(v) => arg!(22, *v),
        Op::JumpIfFalse(v) => arg!(23, *v),
        Op::JumpIfTrue(v) => arg!(24, *v),
        Op::Call(v) => arg!(25, *v),
        Op::MakeArray(v) => arg!(26, *v),
        Op::GetIndex => out.push(27),
        Op::Closure { function, name } => {
            arg!(28, *function);
            put_string(out, name)?
        }
        Op::EnterScope => out.push(29),
        Op::ExitScope => out.push(30),
        Op::Assert => out.push(31),
        Op::Throw => out.push(32),
        Op::TryBegin { handler, name } => {
            arg!(35, *handler);
            put_string(out, name)?;
        }
        Op::TryEnd => out.push(36),
        Op::Return => out.push(33),
        Op::Halt => out.push(34),
    }
    Ok(())
}
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}
impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).ok_or("Повреждённый байткод")?;
        if end > self.data.len() {
            return Err("Обрезанный байткод".into());
        }
        let x = &self.data[self.at..end];
        self.at = end;
        Ok(x)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn count(&mut self) -> Result<usize, String> {
        let n = self.u32()? as usize;
        if n > MAX_ITEMS {
            Err("Слишком много элементов в байткоде".into())
        } else {
            Ok(n)
        }
    }
    fn string(&mut self) -> Result<String, String> {
        let n = self.count()?;
        String::from_utf8(self.take(n)?.to_vec())
            .map_err(|_| "Некорректная UTF-8 строка в байткоде".into())
    }
    fn constant(&mut self) -> Result<Constant, String> {
        Ok(match self.u8()? {
            0 => Constant::Number(f64::from_le_bytes(self.take(8)?.try_into().unwrap())),
            1 => Constant::String(self.string()?),
            2 => match self.u8()? {
                0 => Constant::Boolean(false),
                1 => Constant::Boolean(true),
                _ => return Err("Некорректная константа Boolean".into()),
            },
            3 => Constant::Null,
            _ => return Err("Неизвестный тип константы".into()),
        })
    }
    fn op(&mut self) -> Result<Op, String> {
        Ok(match self.u8()? {
            0 => Op::Constant(self.count()?),
            4 => Op::Load(self.string()?),
            5 => Op::Define(self.string()?),
            6 => Op::Assign(self.string()?),
            7 => Op::Pop,
            8 => Op::Print,
            9 => Op::Add,
            10 => Op::Sub,
            11 => Op::Mul,
            12 => Op::Div,
            13 => Op::Mod,
            14 => Op::Negate,
            15 => Op::Not,
            16 => Op::Equal,
            17 => Op::NotEqual,
            18 => Op::Greater,
            19 => Op::GreaterEqual,
            20 => Op::Less,
            21 => Op::LessEqual,
            22 => Op::Jump(self.count()?),
            23 => Op::JumpIfFalse(self.count()?),
            24 => Op::JumpIfTrue(self.count()?),
            25 => Op::Call(self.count()?),
            26 => Op::MakeArray(self.count()?),
            27 => Op::GetIndex,
            28 => Op::Closure {
                function: self.count()?,
                name: self.string()?,
            },
            29 => Op::EnterScope,
            30 => Op::ExitScope,
            31 => Op::Assert,
            32 => Op::Throw,
            33 => Op::Return,
            34 => Op::Halt,
            35 => Op::TryBegin {
                handler: self.count()?,
                name: self.string()?,
            },
            36 => Op::TryEnd,
            37 => Op::SetIndex(self.string()?),
            _ => return Err("Неизвестная инструкция байткода".into()),
        })
    }
}
