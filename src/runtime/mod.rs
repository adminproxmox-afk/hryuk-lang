use crate::{
    parser::{Expr, Literal, Stmt, StmtKind},
    token::TokenKind,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fmt,
    io::{self, Write},
    rc::{Rc, Weak},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeError {
    pub message: String,
    pub line: usize,
    pub column: usize,
    pub start: usize,
    pub end: usize,
    pub source: Option<std::path::PathBuf>,
}
impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}:{}", self.message, self.line, self.column)
    }
}
impl std::error::Error for RuntimeError {}

#[derive(Clone)]
pub enum Value {
    Number(f64),
    String(String),
    Boolean(bool),
    Null,
    Array(Rc<RefCell<Vec<Value>>>),
    Function(Rc<Function>),
    Builtin(&'static str),
}
impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self)
    }
}
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        format_value(self, f, &mut HashSet::new(), 0)
    }
}
fn format_value(
    value: &Value,
    f: &mut fmt::Formatter<'_>,
    arrays: &mut HashSet<usize>,
    depth: usize,
) -> fmt::Result {
    match value {
        Value::Number(n) => write!(
            f,
            "{}",
            if n.fract() == 0.0 {
                format!("{n:.0}")
            } else {
                n.to_string()
            }
        ),
        Value::String(s) => write!(f, "{s}"),
        Value::Boolean(b) => write!(f, "{}", if *b { "ИСТИНА" } else { "ЛОЖЬ" }),
        Value::Null => write!(f, "ПУСТО"),
        Value::Array(array) => {
            let identity = Rc::as_ptr(array) as usize;
            if !arrays.insert(identity) {
                return write!(f, "<цикл>");
            }
            if depth >= 256 {
                arrays.remove(&identity);
                return write!(f, "<глубина>");
            }
            write!(f, "[")?;
            for (i, value) in array.borrow().iter().enumerate() {
                if i > 0 {
                    write!(f, ", ")?;
                }
                format_value(value, f, arrays, depth + 1)?;
            }
            arrays.remove(&identity);
            write!(f, "]")
        }
        Value::Function(_) => write!(f, "<функция>"),
        Value::Builtin(_) => write!(f, "<стандартная функция>"),
    }
}
impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Number(_) => "число",
            Self::String(_) => "строка",
            Self::Boolean(_) => "логическое значение",
            Self::Null => "пустота",
            Self::Array(_) => "массив",
            Self::Function(_) | Self::Builtin(_) => "функция",
        }
    }
}

#[derive(Clone)]
pub struct Function {
    params: Vec<String>,
    body: Vec<Stmt>,
    closure: Env,
}
#[derive(Clone)]
struct Env(Rc<RefCell<Scope>>);
type EnvironmentRegistry = Rc<RefCell<Vec<Weak<RefCell<Scope>>>>>;
struct Scope {
    values: HashMap<String, Value>,
    parent: Option<Env>,
}
impl Env {
    fn new(parent: Option<Env>, registry: &EnvironmentRegistry) -> Self {
        let scope = Rc::new(RefCell::new(Scope {
            values: HashMap::new(),
            parent,
        }));
        registry.borrow_mut().push(Rc::downgrade(&scope));
        Self(scope)
    }
    fn define(&self, n: String, v: Value) {
        self.0.borrow_mut().values.insert(n, v);
    }
    fn get(&self, n: &str) -> Option<Value> {
        let s = self.0.borrow();
        s.values
            .get(n)
            .cloned()
            .or_else(|| s.parent.as_ref().and_then(|p| p.get(n)))
    }
    fn assign(&self, n: &str, v: Value) -> bool {
        let mut s = self.0.borrow_mut();
        if s.values.contains_key(n) {
            s.values.insert(n.into(), v);
            true
        } else {
            let p = s.parent.clone();
            drop(s);
            p.is_some_and(|parent| parent.assign(n, v))
        }
    }
}

#[derive(Debug, Clone)]
enum Flow {
    Normal,
    Return(Value),
    Break,
    Continue,
    Stop,
}
pub struct Interpreter {
    globals: Env,
    environments: EnvironmentRegistry,
    output: Vec<String>,
    stream_output: bool,
    steps: u64,
    current_line: usize,
    current_column: usize,
    current_span: crate::token::SourceSpan,
    current_source: Option<std::path::PathBuf>,
    call_depth: usize,
}
impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}
impl Interpreter {
    pub fn new() -> Self {
        let environments = Rc::new(RefCell::new(Vec::new()));
        let globals = Env::new(None, &environments);
        for &name in crate::stdlib::BUILTIN_NAMES {
            globals.define(name.into(), Value::Builtin(name));
        }
        Self {
            globals,
            environments,
            output: Vec::new(),
            stream_output: false,
            steps: 0,
            current_line: 1,
            current_column: 1,
            current_span: crate::token::SourceSpan::default(),
            current_source: None,
            call_depth: 0,
        }
    }
    /// Creates an interpreter that prints each `КРИК` before waiting for later input.
    pub fn new_console() -> Self {
        let mut interpreter = Self::new();
        interpreter.stream_output = true;
        interpreter
    }
    pub fn interpret(&mut self, statements: &[Stmt]) -> Result<Vec<String>, RuntimeError> {
        self.output.clear();
        self.steps = 0;
        let result = self.execute_block(statements, self.globals.clone(), false);
        self.collect_unreachable_environments();
        match result {
            Ok(Flow::Normal | Flow::Stop) => Ok(self.output.clone()),
            Ok(Flow::Return(_)) => Err(self.err("ВЕРНИ вне функции")),
            Ok(Flow::Break) => Err(self.err("ПРЕРВИ вне цикла")),
            Ok(Flow::Continue) => Err(self.err("ПРОДОЛЖАЙ вне цикла")),
            Err(e) => Err(e),
        }
    }
    fn execute_block(
        &mut self,
        body: &[Stmt],
        env: Env,
        scoped: bool,
    ) -> Result<Flow, RuntimeError> {
        let local = if scoped {
            Env::new(Some(env), &self.environments)
        } else {
            env
        };
        for stmt in body {
            self.steps += 1;
            if self.steps > 5_000_000 {
                return Err(self.err("Превышен лимит выполнения (5 000 000 инструкций)"));
            }
            let flow = self.execute(stmt, local.clone())?;
            if !matches!(&flow, Flow::Normal) {
                return Ok(flow);
            }
        }
        Ok(Flow::Normal)
    }
    fn execute(&mut self, s: &Stmt, e: Env) -> Result<Flow, RuntimeError> {
        self.current_line = s.line;
        self.current_column = s.column;
        self.current_span = s.span;
        self.current_source.clone_from(&s.source);
        match &s.kind {
            StmtKind::Print(x) => {
                let v = self.eval(x, e)?;
                let line = v.to_string();
                if self.stream_output {
                    println!("{line}");
                    io::stdout().flush().ok();
                }
                self.output.push(line);
                Ok(Flow::Normal)
            }
            StmtKind::Let(n, x) => {
                let v = if let Some(x) = x {
                    self.eval(x, e.clone())?
                } else {
                    Value::Null
                };
                e.define(n.clone(), v);
                Ok(Flow::Normal)
            }
            StmtKind::Assign(n, x) => {
                let v = self.eval(x, e.clone())?;
                if !e.assign(n, v) {
                    return Err(self.err(&format!("Переменная '{n}' не объявлена")));
                }
                Ok(Flow::Normal)
            }
            StmtKind::AssignIndex(n, index, value) => {
                let index = self.eval(index, e.clone())?;
                let index = match index {
                    Value::Number(n) if n >= 0.0 && n.fract() == 0.0 => n as usize,
                    Value::Number(_) => {
                        return Err(
                            self.err("Индекс массива должен быть целым неотрицательным числом")
                        );
                    }
                    other => {
                        return Err(self.err(&format!(
                            "Индекс массива должен быть числом, получено {}",
                            other.type_name()
                        )));
                    }
                };
                let value = self.eval(value, e.clone())?;
                let Some(Value::Array(array)) = e.get(n) else {
                    return Err(self.err(&format!("'{n}' не является массивом")));
                };
                let mut array = array.borrow_mut();
                let Some(slot) = array.get_mut(index) else {
                    return Err(self.err("Индекс массива вне границ"));
                };
                *slot = value;
                Ok(Flow::Normal)
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let test = self.eval(condition, e.clone())?;
                if self.truthy(&test) {
                    self.execute_block(then_branch, e, true)
                } else {
                    self.execute_block(else_branch, e, true)
                }
            }
            StmtKind::While { condition, body } => {
                loop {
                    self.steps += 1;
                    if self.steps > 5_000_000 {
                        return Err(self.err("Превышен лимит выполнения (5 000 000 инструкций)"));
                    }
                    let test = self.eval(condition, e.clone())?;
                    if !self.truthy(&test) {
                        break;
                    }
                    match self.execute_block(body, e.clone(), true)? {
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        Flow::Stop => return Ok(Flow::Stop),
                        _ => {}
                    }
                }
                Ok(Flow::Normal)
            }
            StmtKind::For {
                variable,
                start,
                end,
                body,
            } => {
                let start_value = self.eval(start, e.clone())?;
                let start = self.number(&start_value)?;
                let end_value = self.eval(end, e.clone())?;
                let end = self.number(&end_value)?;
                let loop_env = Env::new(Some(e), &self.environments);
                loop_env.define(variable.clone(), Value::Number(start));
                let mut current = start;
                while current < end {
                    self.steps += 1;
                    if self.steps > 5_000_000 {
                        return Err(self.err("Превышен лимит выполнения (5 000 000 инструкций)"));
                    }
                    loop_env.assign(variable, Value::Number(current));
                    match self.execute_block(body, loop_env.clone(), true)? {
                        Flow::Break => break,
                        Flow::Return(value) => return Ok(Flow::Return(value)),
                        Flow::Stop => return Ok(Flow::Stop),
                        Flow::Normal | Flow::Continue => {}
                    }
                    current += 1.0;
                }
                Ok(Flow::Normal)
            }
            StmtKind::ForEach {
                variable,
                iterable,
                body,
            } => {
                let iterable = self.eval(iterable, e.clone())?;
                let values = match iterable {
                    Value::Array(values) => values,
                    value => {
                        return Err(self.err(&format!(
                            "ДЛЯ КАЖДОГО ожидает массив, получено {}",
                            value.type_name()
                        )));
                    }
                };
                let loop_env = Env::new(Some(e), &self.environments);
                loop_env.define(variable.clone(), Value::Null);
                let length = values.borrow().len();
                for index in 0..length {
                    self.steps += 1;
                    if self.steps > 5_000_000 {
                        return Err(self.err("Превышен лимит выполнения (5 000 000 инструкций)"));
                    }
                    let value = values
                        .borrow()
                        .get(index)
                        .cloned()
                        .ok_or_else(|| self.err("Массив изменился во время ДЛЯ КАЖДОГО"))?;
                    loop_env.assign(variable, value);
                    match self.execute_block(body, loop_env.clone(), true)? {
                        Flow::Break => break,
                        Flow::Return(value) => return Ok(Flow::Return(value)),
                        Flow::Stop => return Ok(Flow::Stop),
                        Flow::Normal | Flow::Continue => {}
                    }
                }
                Ok(Flow::Normal)
            }
            StmtKind::Function { name, params, body } => {
                e.define(
                    name.clone(),
                    Value::Function(Rc::new(Function {
                        params: params.clone(),
                        body: body.clone(),
                        closure: e.clone(),
                    })),
                );
                Ok(Flow::Normal)
            }
            StmtKind::Return(x) => Ok(Flow::Return(if let Some(x) = x {
                self.eval(x, e)?
            } else {
                Value::Null
            })),
            StmtKind::Break => Ok(Flow::Break),
            StmtKind::Continue => Ok(Flow::Continue),
            StmtKind::Assert(x) => {
                let test = self.eval(x, e.clone())?;
                if self.truthy(&test) {
                    Ok(Flow::Normal)
                } else {
                    Err(self.err("Проверка АХУЕТЬ провалилась"))
                }
            }
            StmtKind::Throw(x) => {
                let message = self.eval(x, e)?.to_string();
                Err(self.err(&message))
            }
            StmtKind::Try {
                body,
                name,
                handler,
            } => match self.execute_block(body, e.clone(), true) {
                Ok(flow) => Ok(flow),
                Err(err) => {
                    let catch = Env::new(Some(e), &self.environments);
                    catch.define(name.clone(), Value::String(err.message));
                    self.execute_block(handler, catch, false)
                }
            },
            StmtKind::EndProgram => Ok(Flow::Stop),
            StmtKind::Import(_) => Err(self.err("ИМПОРТ не был разрешён загрузчиком модулей")),
            StmtKind::Expression(x) => {
                self.eval(x, e)?;
                Ok(Flow::Normal)
            }
        }
    }
    fn eval(&mut self, x: &Expr, e: Env) -> Result<Value, RuntimeError> {
        match x {
            Expr::Located { expression, span } => {
                let previous_line = self.current_line;
                let previous_column = self.current_column;
                let previous_span = self.current_span;
                self.current_line = span.line;
                self.current_column = span.column;
                self.current_span = *span;
                let result = self.eval(expression, e);
                self.current_line = previous_line;
                self.current_column = previous_column;
                self.current_span = previous_span;
                result
            }
            Expr::Literal(v) => Ok(match v {
                Literal::Number(n) => Value::Number(*n),
                Literal::String(s) => Value::String(s.clone()),
                Literal::Boolean(b) => Value::Boolean(*b),
                Literal::Null => Value::Null,
            }),
            Expr::Variable(n) => e
                .get(n)
                .ok_or_else(|| self.err(&format!("Переменная '{n}' не объявлена"))),
            Expr::Array(items) => {
                let mut values = Vec::new();
                for item in items {
                    values.push(self.eval(item, e.clone())?);
                }
                Ok(Value::Array(Rc::new(RefCell::new(values))))
            }
            Expr::Unary { op, right } => {
                let v = self.eval(right, e)?;
                match op {
                    TokenKind::Minus => match v {
                        Value::Number(n) => Ok(Value::Number(-n)),
                        _ => Err(self.err("Унарный минус ждёт число")),
                    },
                    TokenKind::Bang | TokenKind::Not => Ok(Value::Boolean(!self.truthy(&v))),
                    _ => Err(self.err("Неизвестная унарная операция")),
                }
            }
            Expr::Binary { left, op, right } => {
                let a = self.eval(left, e.clone())?;
                if *op == TokenKind::And && !self.truthy(&a) {
                    return Ok(Value::Boolean(false));
                }
                if *op == TokenKind::Or && self.truthy(&a) {
                    return Ok(Value::Boolean(true));
                }
                let b = self.eval(right, e)?;
                self.binary(a, op, b)
            }
            Expr::Call { callee, args } => {
                let target = self.eval(callee, e.clone())?;
                let mut values = Vec::new();
                for arg in args {
                    values.push(self.eval(arg, e.clone())?);
                }
                let previous_line = self.current_line;
                let previous_column = self.current_column;
                let previous_span = self.current_span;
                if let Expr::Located { span, .. } = callee.as_ref() {
                    self.current_line = span.line;
                    self.current_column = span.column;
                    self.current_span = *span;
                }
                let result = self.call(target, values);
                self.current_line = previous_line;
                self.current_column = previous_column;
                self.current_span = previous_span;
                result
            }
            Expr::Index { array, index } => {
                let arr = self.eval(array, e.clone())?;
                let idx = self.eval(index, e)?;
                if let Expr::Located { span, .. } = array.as_ref() {
                    self.current_line = span.line;
                    self.current_column = span.column;
                    self.current_span = *span;
                }
                let i = self.index(idx)?;
                match arr {
                    Value::Array(a) => a
                        .borrow()
                        .get(i)
                        .cloned()
                        .ok_or_else(|| self.err("Индекс массива вне границ")),
                    Value::String(s) => s
                        .chars()
                        .nth(i)
                        .map(|c| Value::String(c.to_string()))
                        .ok_or_else(|| self.err("Индекс строки вне границ")),
                    v => {
                        Err(self.err(&format!("Индексация недоступна для типа {}", v.type_name())))
                    }
                }
            }
        }
    }
    fn binary(&self, a: Value, op: &TokenKind, b: Value) -> Result<Value, RuntimeError> {
        use TokenKind::*;
        match op {
            Plus => match (a, b) {
                (Value::Number(a), Value::Number(b)) => Ok(Value::Number(a + b)),
                (Value::String(a), b) => Ok(Value::String(a + b.to_string().as_str())),
                (a, Value::String(b)) => Ok(Value::String(a.to_string() + &b)),
                (a, b) => Err(self.type_error("сложение", &a, &b)),
            },
            Minus | Star | Slash | Percent => {
                let (x, y) = match (a, b) {
                    (Value::Number(x), Value::Number(y)) => (x, y),
                    (x, y) => return Err(self.type_error("арифметику", &x, &y)),
                };
                if matches!(op, Slash | Percent) && y == 0.0 {
                    return Err(self.err("Деление на ноль"));
                }
                Ok(Value::Number(match op {
                    Minus => x - y,
                    Star => x * y,
                    Slash => x / y,
                    _ => x % y,
                }))
            }
            EqualEqual | BangEqual => {
                let equal = match (&a, &b) {
                    (Value::Number(x), Value::Number(y)) => x == y,
                    (Value::String(x), Value::String(y)) => x == y,
                    (Value::Boolean(x), Value::Boolean(y)) => x == y,
                    (Value::Null, Value::Null) => true,
                    _ => false,
                };
                Ok(Value::Boolean(if *op == EqualEqual {
                    equal
                } else {
                    !equal
                }))
            }
            Greater | GreaterEqual | Less | LessEqual => {
                let ordering = match (&a, &b) {
                    (Value::Number(x), Value::Number(y)) => x.partial_cmp(y),
                    (Value::String(x), Value::String(y)) => Some(x.cmp(y)),
                    (x, y) => return Err(self.type_error("сравнение", x, y)),
                };
                Ok(Value::Boolean(match op {
                    Greater => ordering.is_some_and(|o| o.is_gt()),
                    GreaterEqual => ordering.is_some_and(|o| o.is_ge()),
                    Less => ordering.is_some_and(|o| o.is_lt()),
                    _ => ordering.is_some_and(|o| o.is_le()),
                }))
            }
            And | Or => Ok(Value::Boolean(self.truthy(&a) && self.truthy(&b))),
            _ => Err(self.err("Недопустимая операция")),
        }
    }
    fn call(&mut self, f: Value, args: Vec<Value>) -> Result<Value, RuntimeError> {
        match f {
            Value::Function(fun) => {
                if self.call_depth >= 512 {
                    return Err(self.err("Превышена максимальная глубина вызовов (512)"));
                }
                if args.len() != fun.params.len() {
                    return Err(self.err(&format!(
                        "Функция ожидает {} аргументов, получено {}",
                        fun.params.len(),
                        args.len()
                    )));
                }
                let env = Env::new(Some(fun.closure.clone()), &self.environments);
                for (n, v) in fun.params.iter().zip(args) {
                    env.define(n.clone(), v);
                }
                let (caller_line, caller_column) = (self.current_line, self.current_column);
                let (caller_span, caller_source) = (self.current_span, self.current_source.clone());
                self.call_depth += 1;
                let execution = self.execute_block(&fun.body, env, false);
                self.call_depth -= 1;
                let flow = execution?;
                self.current_line = caller_line;
                self.current_column = caller_column;
                self.current_span = caller_span;
                self.current_source = caller_source;
                match flow {
                    Flow::Return(value) => Ok(value),
                    Flow::Normal => Ok(Value::Null),
                    _ => Err(self.err("ПРЕРВИ и ПРОДОЛЖАЙ допустимы только внутри цикла")),
                }
            }
            Value::Builtin(name) => self.builtin(name, args),
            v => Err(self.err(&format!("Нельзя вызвать значение типа {}", v.type_name()))),
        }
    }
    fn builtin(&mut self, n: &str, a: Vec<Value>) -> Result<Value, RuntimeError> {
        match n {
            "Длина" => {
                self.arity(n, &a, 1)?;
                match &a[0] {
                    Value::String(s) => Ok(Value::Number(s.chars().count() as f64)),
                    Value::Array(v) => Ok(Value::Number(v.borrow().len() as f64)),
                    v => Err(self.err(&format!(
                        "Длина ждёт строку или массив, получено {}",
                        v.type_name()
                    ))),
                }
            }
            "Строка" => {
                self.arity(n, &a, 1)?;
                Ok(Value::String(a[0].to_string()))
            }
            "Число" => {
                self.arity(n, &a, 1)?;
                match &a[0] {
                    Value::Number(n) => Ok(Value::Number(*n)),
                    Value::String(s) => s
                        .parse()
                        .map(Value::Number)
                        .map_err(|_| self.err("Строка не содержит число")),
                    _ => Err(self.err("Число ждёт число или строку")),
                }
            }
            "Абсолютное" => {
                self.arity(n, &a, 1)?;
                match &a[0] {
                    Value::Number(x) => Ok(Value::Number(x.abs())),
                    _ => Err(self.err("Абсолютное ждёт число")),
                }
            }
            "Минимум" | "Максимум" => {
                self.arity(n, &a, 2)?;
                let (left, right) = (self.number(&a[0])?, self.number(&a[1])?);
                Ok(Value::Number(if n == "Минимум" {
                    left.min(right)
                } else {
                    left.max(right)
                }))
            }
            "Корень" => {
                self.arity(n, &a, 1)?;
                let number = self.number(&a[0])?;
                if number < 0.0 {
                    return Err(self.err("Корень ожидает неотрицательное число"));
                }
                Ok(Value::Number(number.sqrt()))
            }
            "Степень" => {
                self.arity(n, &a, 2)?;
                let (base, exponent) = (self.number(&a[0])?, self.number(&a[1])?);
                Ok(Value::Number(base.powf(exponent)))
            }
            "Округлить" | "Пол" | "Потолок" => {
                self.arity(n, &a, 1)?;
                let number = self.number(&a[0])?;
                Ok(Value::Number(match n {
                    "Округлить" => number.round(),
                    "Пол" => number.floor(),
                    _ => number.ceil(),
                }))
            }
            "Тип" => {
                self.arity(n, &a, 1)?;
                Ok(Value::String(a[0].type_name().to_owned()))
            }
            "Случайное" => {
                self.arity(n, &a, 2)?;
                let (lo, hi) = (self.number(&a[0])?, self.number(&a[1])?);
                if !lo.is_finite() || !hi.is_finite() {
                    return Err(self.err("Случайное ожидает конечные границы"));
                }
                if lo > hi {
                    return Err(self.err("Случайное: нижняя граница больше верхней"));
                }
                let seed = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos() as u64;
                let fraction = seed as f64 / u64::MAX as f64;
                let value = if (hi - lo).is_finite() {
                    lo + fraction * (hi - lo)
                } else {
                    lo * (1.0 - fraction) + hi * fraction
                };
                Ok(Value::Number(value.clamp(lo, hi)))
            }
            "Время" => {
                self.arity(n, &a, 0)?;
                Ok(Value::Number(
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs_f64(),
                ))
            }
            "Ввод" => {
                if a.len() > 1 {
                    return Err(self.err("Ввод принимает 0 или 1 аргумент"));
                }
                if let Some(p) = a.first() {
                    print!("{p}");
                    io::stdout().flush().ok();
                }
                let mut s = String::new();
                io::stdin()
                    .read_line(&mut s)
                    .map_err(|e| self.err(&format!("Ошибка ввода: {e}")))?;
                Ok(Value::String(s.trim_end().to_owned()))
            }
            "Добавить" => {
                self.arity(n, &a, 2)?;
                match &a[0] {
                    Value::Array(v) => {
                        v.borrow_mut().push(a[1].clone());
                        Ok(Value::Null)
                    }
                    x => {
                        Err(self.err(&format!("Добавить ждёт массив, получено {}", x.type_name())))
                    }
                }
            }
            "Вставить" => {
                self.arity(n, &a, 3)?;
                let Value::Array(array) = &a[0] else {
                    return Err(self.err(&format!(
                        "Вставить ждёт массив, получено {}",
                        a[0].type_name()
                    )));
                };
                let index = self.index(a[1].clone())?;
                let mut array = array.borrow_mut();
                if index > array.len() {
                    return Err(self.err("Индекс вставки за пределами массива"));
                }
                array.insert(index, a[2].clone());
                Ok(Value::Null)
            }
            "Удалить" => {
                self.arity(n, &a, 2)?;
                let Value::Array(array) = &a[0] else {
                    return Err(self.err(&format!(
                        "Удалить ждёт массив, получено {}",
                        a[0].type_name()
                    )));
                };
                let index = self.index(a[1].clone())?;
                let mut array = array.borrow_mut();
                if index >= array.len() {
                    return Err(self.err("Индекс удаления вне границ массива"));
                }
                Ok(array.remove(index))
            }
            "УдалитьПоследний" => {
                self.arity(n, &a, 1)?;
                match &a[0] {
                    Value::Array(v) => Ok(v.borrow_mut().pop().unwrap_or(Value::Null)),
                    x => Err(self.err(&format!(
                        "УдалитьПоследний ждёт массив, получено {}",
                        x.type_name()
                    ))),
                }
            }
            "Содержит" | "НачинаетсяС" | "ЗаканчиваетсяНа" => {
                self.arity(n, &a, 2)?;
                let (Value::String(text), Value::String(part)) = (&a[0], &a[1]) else {
                    return Err(self.err(&format!("{n} ждёт две строки")));
                };
                let result = match n {
                    "Содержит" => text.contains(part),
                    "НачинаетсяС" => text.starts_with(part),
                    _ => text.ends_with(part),
                };
                Ok(Value::Boolean(result))
            }
            "Разделить" => {
                self.arity(n, &a, 2)?;
                let (Value::String(text), Value::String(separator)) = (&a[0], &a[1]) else {
                    return Err(self.err("Разделить ждёт две строки"));
                };
                if separator.is_empty() {
                    return Err(self.err("Разделитель не может быть пустым"));
                }
                Ok(Value::Array(Rc::new(RefCell::new(
                    text.split(separator)
                        .map(|part| Value::String(part.to_owned()))
                        .collect(),
                ))))
            }
            "Объединить" => {
                self.arity(n, &a, 2)?;
                let (Value::Array(parts), Value::String(separator)) = (&a[0], &a[1]) else {
                    return Err(self.err("Объединить ждёт массив и строку-разделитель"));
                };
                let parts = parts.borrow();
                let mut joined = Vec::with_capacity(parts.len());
                for value in parts.iter() {
                    if let Value::String(part) = value {
                        joined.push(part.as_str());
                    } else {
                        return Err(self.err("Объединить ждёт массив строк"));
                    }
                }
                Ok(Value::String(joined.join(separator)))
            }
            "Заменить" => {
                self.arity(n, &a, 3)?;
                let (Value::String(text), Value::String(from), Value::String(to)) =
                    (&a[0], &a[1], &a[2])
                else {
                    return Err(self.err("Заменить ждёт три строки"));
                };
                if from.is_empty() {
                    return Err(self.err("Заменить не принимает пустую искомую строку"));
                }
                Ok(Value::String(text.replace(from, to)))
            }
            "Найти" => {
                self.arity(n, &a, 2)?;
                let (Value::String(text), Value::String(needle)) = (&a[0], &a[1]) else {
                    return Err(self.err("Найти ждёт две строки"));
                };
                let index = text
                    .find(needle)
                    .map(|byte| text[..byte].chars().count() as f64)
                    .unwrap_or(-1.0);
                Ok(Value::Number(index))
            }
            "Подстрока" => {
                self.arity(n, &a, 3)?;
                let Value::String(text) = &a[0] else {
                    return Err(self.err("Подстрока ожидает строку первым аргументом"));
                };
                let start = self.index(a[1].clone())?;
                let length = self.index(a[2].clone())?;
                let end = start
                    .checked_add(length)
                    .ok_or_else(|| self.err("Диапазон подстроки вне границ"))?;
                if end > text.chars().count() {
                    return Err(self.err("Диапазон подстроки вне границ"));
                }
                Ok(Value::String(
                    text.chars().skip(start).take(length).collect(),
                ))
            }
            "ВерхнийРегистр" | "НижнийРегистр" | "Обрезать" => {
                self.arity(n, &a, 1)?;
                let Value::String(text) = &a[0] else {
                    return Err(self.err(&format!("{n} ждёт строку")));
                };
                let result = match n {
                    "ВерхнийРегистр" => text.to_uppercase(),
                    "НижнийРегистр" => text.to_lowercase(),
                    _ => text.trim().to_owned(),
                };
                Ok(Value::String(result))
            }
            "ФайлЧитать" => {
                self.arity(n, &a, 1)?;
                let path = self.path_argument(n, &a[0])?;
                std::fs::read_to_string(&path)
                    .map(Value::String)
                    .map_err(|error| self.err(&format!("Не удалось прочитать файл: {error}")))
            }
            "ФайлЗаписать" | "ФайлДобавить" => {
                self.arity(n, &a, 2)?;
                let path = self.path_argument(n, &a[0])?;
                let Value::String(contents) = &a[1] else {
                    return Err(self.err(&format!("{n} ожидает текст во втором аргументе")));
                };
                let result = if n == "ФайлЗаписать" {
                    std::fs::write(path, contents)
                } else {
                    use std::io::Write as _;
                    std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(path)
                        .and_then(|mut file| file.write_all(contents.as_bytes()))
                };
                result
                    .map(|()| Value::Null)
                    .map_err(|error| self.err(&format!("Не удалось изменить файл: {error}")))
            }
            "ФайлСуществует" => {
                self.arity(n, &a, 1)?;
                let path = self.path_argument(n, &a[0])?;
                Ok(Value::Boolean(path.is_file()))
            }
            "ФайлУдалить" => {
                self.arity(n, &a, 1)?;
                let path = self.path_argument(n, &a[0])?;
                std::fs::remove_file(path)
                    .map(|()| Value::Null)
                    .map_err(|error| self.err(&format!("Не удалось удалить файл: {error}")))
            }
            _ => Err(self.err("Неизвестная стандартная функция")),
        }
    }
    fn arity(&self, n: &str, a: &[Value], count: usize) -> Result<(), RuntimeError> {
        if a.len() == count {
            Ok(())
        } else {
            Err(self.err(&format!(
                "{n} ожидает {count} аргументов, получено {}",
                a.len()
            )))
        }
    }
    fn path_argument(&self, name: &str, value: &Value) -> Result<std::path::PathBuf, RuntimeError> {
        match value {
            Value::String(path) => Ok(path.into()),
            _ => Err(self.err(&format!("{name} ожидает путь-строку"))),
        }
    }
    fn collect_unreachable_environments(&mut self) {
        let mut reachable = HashSet::new();
        Self::mark_env(&self.globals, &mut reachable);
        let environments = self.environments.borrow().clone();
        for weak in environments {
            if let Some(env) = weak.upgrade()
                && !reachable.contains(&(Rc::as_ptr(&env) as usize))
            {
                let mut scope = env.borrow_mut();
                scope.values.clear();
                scope.parent = None;
            }
        }
        self.environments
            .borrow_mut()
            .retain(|environment| environment.strong_count() > 0);
    }

    fn mark_env(env: &Env, reachable: &mut HashSet<usize>) {
        let identity = Rc::as_ptr(&env.0) as usize;
        if !reachable.insert(identity) {
            return;
        }
        let (values, parent) = {
            let scope = env.0.borrow();
            (
                scope.values.values().cloned().collect::<Vec<_>>(),
                scope.parent.clone(),
            )
        };
        if let Some(parent) = parent {
            Self::mark_env(&parent, reachable);
        }
        for value in values {
            Self::mark_value(&value, reachable);
        }
    }

    fn mark_value(value: &Value, reachable: &mut HashSet<usize>) {
        match value {
            Value::Function(function) => Self::mark_env(&function.closure, reachable),
            Value::Array(array) => {
                if !reachable.insert(Rc::as_ptr(array) as usize) {
                    return;
                }
                let values = array.borrow().clone();
                for value in &values {
                    Self::mark_value(value, reachable);
                }
            }
            _ => {}
        }
    }

    fn number(&self, v: &Value) -> Result<f64, RuntimeError> {
        if let Value::Number(n) = v {
            Ok(*n)
        } else {
            Err(self.err(&format!("Ожидалось число, получено {}", v.type_name())))
        }
    }
    fn index(&self, v: Value) -> Result<usize, RuntimeError> {
        match v {
            Value::Number(n) if n >= 0.0 && n.fract() == 0.0 && n <= usize::MAX as f64 => {
                Ok(n as usize)
            }
            _ => Err(self.err("Индекс должен быть целым неотрицательным числом")),
        }
    }
    fn truthy(&self, v: &Value) -> bool {
        match v {
            Value::Boolean(b) => *b,
            Value::Null => false,
            _ => true,
        }
    }
    fn type_error(&self, op: &str, a: &Value, b: &Value) -> RuntimeError {
        self.err(&format!(
            "Нельзя выполнить {op} для типов {} и {}",
            a.type_name(),
            b.type_name()
        ))
    }
    fn err(&self, m: &str) -> RuntimeError {
        RuntimeError {
            message: m.into(),
            line: self.current_line,
            column: self.current_column,
            start: self.current_span.start,
            end: self.current_span.end,
            source: self.current_source.clone(),
        }
    }
}

impl Drop for Interpreter {
    fn drop(&mut self) {
        let environments = self.environments.borrow().clone();
        for environment in environments {
            if let Some(environment) = environment.upgrade() {
                let mut scope = environment.borrow_mut();
                scope.values.clear();
                scope.parent = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Lexer, Parser};
    fn run(src: &str) -> Vec<String> {
        let ast = Parser::new(Lexer::tokenize(src).unwrap()).parse().unwrap();
        Interpreter::new().interpret(&ast).unwrap()
    }
    #[test]
    fn executes_variables_loops_and_functions() {
        assert_eq!(
            run(
                "ФУНКЦИЯ удвоить(x)\nВЕРНИ x * 2\nКОНЕЦ\nЧЕЛ i = 0\nПОКА i < 3\nКРИК удвоить(i)\ni = i + 1\nКОНЕЦ"
            ),
            ["0", "2", "4"]
        );
    }
    #[test]
    fn evaluates_arrays_and_builtins() {
        assert_eq!(
            run("ЧЕЛ a = [4, 9]\nДобавить(a, 16)\nКРИК a[2]\nКРИК Длина(a)"),
            ["16", "3"]
        );
    }
    #[test]
    fn catches_runtime_errors() {
        assert_eq!(
            run("ПОПЫТКА\nПЕРЕПОЛОХ \"ой\"\nСПАСАЙСЯ ошибка\nКРИК ошибка\nКОНЕЦ"),
            ["ой"]
        );
    }

    #[test]
    fn collection_breaks_unreachable_recursive_closure_cycles() {
        let ast = Parser::new(
            Lexer::tokenize(
                "ФУНКЦИЯ создать()\nФУНКЦИЯ локальная()\nВЕРНИ 1\nКОНЕЦ\nКОНЕЦ\nсоздать()",
            )
            .unwrap(),
        )
        .parse()
        .unwrap();
        let mut interpreter = Interpreter::new();
        interpreter.interpret(&ast).unwrap();
        let live = interpreter
            .environments
            .borrow()
            .iter()
            .filter(|env| env.strong_count() > 0)
            .count();
        assert_eq!(live, 1, "only the rooted global environment should remain");
    }

    #[test]
    fn collection_preserves_escaping_closures_between_repl_runs() {
        let mut interpreter = Interpreter::new();
        for source in [
            "ФУНКЦИЯ создать()\nЧЕЛ n = 0\nФУНКЦИЯ следующий()\nn = n + 1\nВЕРНИ n\nКОНЕЦ\nВЕРНИ следующий\nКОНЕЦ\nЧЕЛ callback = создать()",
            "КРИК callback()\nКРИК callback()",
        ] {
            let ast = Parser::new(Lexer::tokenize(source).unwrap())
                .parse()
                .unwrap();
            let output = interpreter.interpret(&ast).unwrap();
            if source.starts_with("КРИК") {
                assert_eq!(output, ["1", "2"]);
            }
        }
    }

    #[test]
    fn interpreter_drop_breaks_global_function_cycles() {
        let mut interpreter = Interpreter::new();
        let global = Rc::downgrade(&interpreter.globals.0);
        let ast = Parser::new(
            Lexer::tokenize("ФУНКЦИЯ рекурсивная()\nВЕРНИ рекурсивная()\nКОНЕЦ").unwrap(),
        )
        .parse()
        .unwrap();
        interpreter.interpret(&ast).unwrap();
        drop(interpreter);
        assert!(global.upgrade().is_none());
    }

    #[test]
    fn reachability_scan_handles_self_referential_arrays() {
        let ast = Parser::new(Lexer::tokenize("ЧЕЛ a = []\nДобавить(a, a)").unwrap())
            .parse()
            .unwrap();
        Interpreter::new().interpret(&ast).unwrap();
    }
}
