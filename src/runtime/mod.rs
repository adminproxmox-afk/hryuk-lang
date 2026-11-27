use crate::{
    parser::{Expr, Literal, Stmt, StmtKind},
    token::TokenKind,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    fmt,
    io::{self, Write},
    rc::Rc,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeError {
    pub message: String,
    pub line: usize,
    pub column: usize,
    pub start: usize,
    pub end: usize,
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
        match self {
            Self::Number(n) => write!(
                f,
                "{}",
                if n.fract() == 0.0 {
                    format!("{n:.0}")
                } else {
                    n.to_string()
                }
            ),
            Self::String(s) => write!(f, "{s}"),
            Self::Boolean(b) => write!(f, "{}", if *b { "ИСТИНА" } else { "ЛОЖЬ" }),
            Self::Null => write!(f, "ПУСТО"),
            Self::Array(a) => {
                write!(f, "[")?;
                for (i, v) in a.borrow().iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{v}")?;
                }
                write!(f, "]")
            }
            Self::Function(_) => write!(f, "<функция>"),
            Self::Builtin(_) => write!(f, "<стандартная функция>"),
        }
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
struct Scope {
    values: HashMap<String, Value>,
    parent: Option<Env>,
}
impl Env {
    fn new(parent: Option<Env>) -> Self {
        Self(Rc::new(RefCell::new(Scope {
            values: HashMap::new(),
            parent,
        })))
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
    output: Vec<String>,
    steps: u64,
    current_line: usize,
    current_column: usize,
    current_span: crate::token::SourceSpan,
    call_depth: usize,
}
impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}
impl Interpreter {
    pub fn new() -> Self {
        let globals = Env::new(None);
        for name in [
            "Длина",
            "Строка",
            "Число",
            "Абсолютное",
            "Случайное",
            "Время",
            "Ввод",
            "Добавить",
            "УдалитьПоследний",
        ] {
            globals.define(name.into(), Value::Builtin(name));
        }
        Self {
            globals,
            output: Vec::new(),
            steps: 0,
            current_line: 1,
            current_column: 1,
            current_span: crate::token::SourceSpan::default(),
            call_depth: 0,
        }
    }
    pub fn interpret(&mut self, statements: &[Stmt]) -> Result<Vec<String>, RuntimeError> {
        self.output.clear();
        self.steps = 0;
        let result = self.execute_block(statements, self.globals.clone(), false);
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
        let local = if scoped { Env::new(Some(env)) } else { env };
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
        match &s.kind {
            StmtKind::Print(x) => {
                let v = self.eval(x, e)?;
                self.output.push(v.to_string());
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
                    let catch = Env::new(Some(e));
                    catch.define(name.clone(), Value::String(err.message));
                    self.execute_block(handler, catch, false)
                }
            },
            StmtKind::EndProgram => Ok(Flow::Stop),
            StmtKind::Expression(x) => {
                self.eval(x, e)?;
                Ok(Flow::Normal)
            }
        }
    }
    fn eval(&mut self, x: &Expr, e: Env) -> Result<Value, RuntimeError> {
        match x {
            Expr::Located { expression, span } => {
                self.current_line = span.line;
                self.current_column = span.column;
                self.current_span = *span;
                self.eval(expression, e)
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
                self.call(target, values)
            }
            Expr::Index { array, index } => {
                let arr = self.eval(array, e.clone())?;
                let idx = self.eval(index, e)?;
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
                    (x, y) => return Err(self.type_error("арифметика", &x, &y)),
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
                let env = Env::new(Some(fun.closure.clone()));
                for (n, v) in fun.params.iter().zip(args) {
                    env.define(n.clone(), v);
                }
                let (caller_line, caller_column) = (self.current_line, self.current_column);
                self.call_depth += 1;
                let execution = self.execute_block(&fun.body, env, false);
                self.call_depth -= 1;
                self.current_line = caller_line;
                self.current_column = caller_column;
                match execution? {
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
            "Случайное" => {
                self.arity(n, &a, 2)?;
                let (lo, hi) = (self.number(&a[0])?, self.number(&a[1])?);
                if lo > hi {
                    return Err(self.err("Случайное: нижняя граница больше верхней"));
                }
                let seed = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos() as u64;
                Ok(Value::Number(
                    lo + (seed as f64 / u64::MAX as f64) * (hi - lo),
                ))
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
}
