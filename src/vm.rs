use crate::compiler::{Bytecode, Constant, FunctionCode, Op};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fmt,
    io::{self, Write},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: u64 = 5_000_000;
#[derive(Clone)]
enum Value {
    Number(f64),
    String(String),
    Bool(bool),
    Null,
    Array(Rc<RefCell<Vec<Value>>>),
    Function(usize, Env),
    Builtin(&'static str),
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
            p.is_some_and(|p| p.assign(n, v))
        }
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
        Value::Bool(b) => write!(f, "{}", if *b { "ИСТИНА" } else { "ЛОЖЬ" }),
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
                    write!(f, ", ")?
                }
                format_value(value, f, arrays, depth + 1)?
            }
            arrays.remove(&identity);
            write!(f, "]")
        }
        Value::Function(..) => write!(f, "<функция>"),
        Value::Builtin(..) => write!(f, "<стандартная функция>"),
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmError {
    pub message: String,
    pub line: usize,
    pub column: usize,
    pub start: usize,
    pub end: usize,
    pub source: Option<std::path::PathBuf>,
}
impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}:{}", self.message, self.line, self.column)
    }
}
impl std::error::Error for VmError {}
pub struct Vm {
    bytecode: Bytecode,
    globals: Env,
    output: Vec<String>,
    steps: u64,
    depth: usize,
    at: (usize, usize),
    span: (usize, usize),
    source: Option<std::path::PathBuf>,
    console: Option<ConsoleIo>,
    stream_output: bool,
    cancel: Option<Arc<AtomicBool>>,
}
struct ConsoleIo {
    prompt_tx: Sender<String>,
    answer_rx: Receiver<String>,
    output_tx: Sender<String>,
}
struct Handler {
    target: usize,
    name: String,
    env: Env,
    stack_len: usize,
}
enum Step {
    Next,
    Return(Value),
    Halt,
}
impl Vm {
    pub fn new(bytecode: Bytecode) -> Self {
        let globals = Env::new(None);
        for &n in crate::stdlib::BUILTIN_NAMES {
            globals.define(n.into(), Value::Builtin(n))
        }
        Self {
            bytecode,
            globals,
            output: vec![],
            steps: 0,
            depth: 0,
            at: (1, 1),
            span: (0, 0),
            source: None,
            console: None,
            stream_output: false,
            cancel: None,
        }
    }
    pub fn run(&mut self) -> Result<Vec<String>, VmError> {
        self.output.clear();
        self.steps = 0;
        let f = self.bytecode.functions[self.bytecode.main].clone();
        self.execute(&f, self.globals.clone(), true)?;
        Ok(self.output.clone())
    }
    /// Runs bytecode with stdout output visible before subsequent console input.
    pub fn run_terminal(&mut self) -> Result<Vec<String>, VmError> {
        self.stream_output = true;
        let result = self.run();
        self.stream_output = false;
        result
    }
    pub fn run_with_console(
        &mut self,
        prompt_tx: Sender<String>,
        answer_rx: Receiver<String>,
        output_tx: Sender<String>,
        cancel: Arc<AtomicBool>,
    ) -> Result<Vec<String>, VmError> {
        self.console = Some(ConsoleIo {
            prompt_tx,
            answer_rx,
            output_tx,
        });
        self.cancel = Some(cancel);
        let result = self.run();
        self.console = None;
        self.cancel = None;
        result
    }
    fn execute(&mut self, f: &FunctionCode, mut env: Env, main: bool) -> Result<Value, VmError> {
        let mut s = vec![];
        let mut ip = 0;
        let mut handlers: Vec<Handler> = Vec::new();
        loop {
            if self
                .cancel
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Relaxed))
            {
                return Err(self.err("Выполнение остановлено пользователем"));
            }
            if self.steps >= LIMIT {
                return Err(self.err("Превышен лимит выполнения (5 000 000 инструкций)"));
            }
            self.steps += 1;
            let ins = f
                .code
                .get(ip)
                .cloned()
                .ok_or_else(|| self.err("Счётчик команд вне функции"))?;
            ip += 1;
            self.at = (ins.line, ins.column);
            self.span = (ins.start, ins.end);
            self.source.clone_from(&ins.source);
            let mut updated_env = env.clone();
            let step = (|| -> Result<Step, VmError> {
                match ins.op {
                    Op::Constant(i) => {
                        let value = match self
                            .bytecode
                            .constants
                            .get(i)
                            .ok_or_else(|| self.err("Некорректная ссылка на константу"))?
                        {
                            Constant::Number(n) => Value::Number(*n),
                            Constant::String(s) => Value::String(s.clone()),
                            Constant::Boolean(b) => Value::Bool(*b),
                            Constant::Null => Value::Null,
                        };
                        s.push(value);
                    }
                    Op::Load(n) => s.push(
                        updated_env
                            .get(&n)
                            .ok_or_else(|| self.err(&format!("Переменная '{n}' не объявлена")))?,
                    ),
                    Op::Define(n) => updated_env.define(n, pop(&mut s, self)?),
                    Op::Assign(n) => {
                        let v = pop(&mut s, self)?;
                        if !updated_env.assign(&n, v) {
                            return Err(self.err(&format!("Переменная '{n}' не объявлена")));
                        }
                    }
                    Op::SetIndex(n) => {
                        let value = pop(&mut s, self)?;
                        let i = index(pop(&mut s, self)?, self)?;
                        let Some(Value::Array(array)) = updated_env.get(&n) else {
                            return Err(self.err(&format!("'{n}' не является массивом")));
                        };
                        let mut array = array.borrow_mut();
                        let Some(slot) = array.get_mut(i) else {
                            return Err(self.err("Индекс массива вне границ"));
                        };
                        *slot = value;
                    }
                    Op::Pop => {
                        pop(&mut s, self)?;
                    }
                    Op::Print => {
                        let line = pop(&mut s, self)?.to_string();
                        if let Some(console) = &self.console {
                            let _ = console.output_tx.send(line.clone());
                        } else if self.stream_output {
                            println!("{line}");
                            io::stdout().flush().ok();
                        }
                        self.output.push(line);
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
                    | Op::LessEqual => {
                        let b = pop(&mut s, self)?;
                        let a = pop(&mut s, self)?;
                        s.push(binary(a, ins.op, b).map_err(|e| self.err(&e))?);
                    }
                    Op::Negate => match pop(&mut s, self)? {
                        Value::Number(n) => s.push(Value::Number(-n)),
                        _ => return Err(self.err("Унарный минус ждёт число")),
                    },
                    Op::Not => {
                        let v = pop(&mut s, self)?;
                        s.push(Value::Bool(!truthy(&v)))
                    }
                    Op::Jump(to) => ip = to,
                    Op::JumpIfFalse(to) => {
                        let v = pop(&mut s, self)?;
                        if !truthy(&v) {
                            ip = to
                        }
                    }
                    Op::JumpIfTrue(to) => {
                        let v = pop(&mut s, self)?;
                        if truthy(&v) {
                            ip = to
                        }
                    }
                    Op::MakeArray(n) => {
                        let values = take(&mut s, n, self)?;
                        s.push(Value::Array(Rc::new(RefCell::new(values))))
                    }
                    Op::GetIndex => {
                        let i = index(pop(&mut s, self)?, self)?;
                        let a = pop(&mut s, self)?;
                        let v = match a {
                            Value::Array(a) => a
                                .borrow()
                                .get(i)
                                .cloned()
                                .ok_or_else(|| self.err("Индекс массива вне границ"))?,
                            Value::String(a) => Value::String(
                                a.chars()
                                    .nth(i)
                                    .ok_or_else(|| self.err("Индекс строки вне границ"))?
                                    .to_string(),
                            ),
                            v => {
                                return Err(
                                    self.err(&format!("Индексация недоступна для типа {}", ty(&v)))
                                );
                            }
                        };
                        s.push(v)
                    }
                    Op::Closure { function, name } => {
                        updated_env.define(name, Value::Function(function, updated_env.clone()))
                    }
                    Op::EnterScope => updated_env = Env::new(Some(updated_env.clone())),
                    Op::ExitScope => {
                        let parent = updated_env
                            .0
                            .borrow()
                            .parent
                            .clone()
                            .ok_or_else(|| self.err("Повреждённая область видимости"))?;
                        updated_env = parent
                    }
                    Op::Call(n) => {
                        let args = take(&mut s, n, self)?;
                        let c = pop(&mut s, self)?;
                        s.push(self.call(c, args)?)
                    }
                    Op::Assert => {
                        if !truthy(&pop(&mut s, self)?) {
                            return Err(self.err("Проверка АХУЕТЬ провалилась"));
                        }
                    }
                    Op::Throw => return Err(self.err(&pop(&mut s, self)?.to_string())),
                    Op::TryBegin { handler, name } => handlers.push(Handler {
                        target: handler,
                        name,
                        env: updated_env.clone(),
                        stack_len: s.len(),
                    }),
                    Op::TryEnd => {
                        handlers
                            .pop()
                            .ok_or_else(|| self.err("Стек обработчиков повреждён"))?;
                    }
                    Op::Return => return Ok(Step::Return(pop(&mut s, self)?)),
                    Op::Halt => return Ok(Step::Halt),
                }
                Ok(Step::Next)
            })();
            match step {
                Ok(Step::Next) => env = updated_env,
                Ok(Step::Return(value)) => return Ok(value),
                Ok(Step::Halt) => return Ok(Value::Null),
                Err(error) => {
                    if let Some(handler) = handlers.pop() {
                        s.truncate(handler.stack_len);
                        env = Env::new(Some(handler.env));
                        env.define(handler.name, Value::String(error.message));
                        ip = handler.target;
                    } else {
                        return Err(error);
                    }
                }
            }
            if main && ip > f.code.len() {
                return Err(self.err("Некорректный переход"));
            }
        }
    }
    fn call(&mut self, c: Value, args: Vec<Value>) -> Result<Value, VmError> {
        match c {
            Value::Function(i, closure) => {
                if self.depth >= 512 {
                    return Err(self.err("Превышена максимальная глубина вызовов (512)"));
                }
                let f = self
                    .bytecode
                    .functions
                    .get(i)
                    .cloned()
                    .ok_or_else(|| self.err("Некорректная ссылка на функцию"))?;
                if args.len() != f.params.len() {
                    return Err(self.err(&format!(
                        "Функция ожидает {} аргументов, получено {}",
                        f.params.len(),
                        args.len()
                    )));
                }
                let e = Env::new(Some(closure));
                for (n, v) in f.params.iter().zip(args) {
                    e.define(n.clone(), v)
                }
                self.depth += 1;
                let r = self.execute(&f, e, false);
                self.depth -= 1;
                r
            }
            Value::Builtin(n) => self.builtin(n, args),
            v => Err(self.err(&format!("Нельзя вызвать значение типа {}", ty(&v)))),
        }
    }
    fn builtin(&mut self, n: &str, a: Vec<Value>) -> Result<Value, VmError> {
        let arity = |k| {
            if a.len() == k {
                Ok(())
            } else {
                Err(self.err(&format!("{n} ожидает {k} аргументов, получено {}", a.len())))
            }
        };
        match n {
            "Длина" => {
                arity(1)?;
                match &a[0] {
                    Value::String(s) => Ok(Value::Number(s.chars().count() as f64)),
                    Value::Array(v) => Ok(Value::Number(v.borrow().len() as f64)),
                    v => {
                        Err(self.err(&format!("Длина ждёт строку или массив, получено {}", ty(v))))
                    }
                }
            }
            "Строка" => {
                arity(1)?;
                Ok(Value::String(a[0].to_string()))
            }
            "Число" => {
                arity(1)?;
                match &a[0] {
                    Value::Number(v) => Ok(Value::Number(*v)),
                    Value::String(v) => v
                        .parse()
                        .map(Value::Number)
                        .map_err(|_| self.err("Строка не содержит число")),
                    _ => Err(self.err("Число ждёт число или строку")),
                }
            }
            "Абсолютное" => {
                arity(1)?;
                if let Value::Number(v) = a[0] {
                    Ok(Value::Number(v.abs()))
                } else {
                    Err(self.err("Абсолютное ждёт число"))
                }
            }
            "Минимум" | "Максимум" => {
                arity(2)?;
                let (left, right) = (number(&a[0], self)?, number(&a[1], self)?);
                Ok(Value::Number(if n == "Минимум" {
                    left.min(right)
                } else {
                    left.max(right)
                }))
            }
            "Корень" => {
                arity(1)?;
                let value = number(&a[0], self)?;
                if value < 0.0 {
                    return Err(self.err("Корень ожидает неотрицательное число"));
                }
                Ok(Value::Number(value.sqrt()))
            }
            "Степень" => {
                arity(2)?;
                let (base, exponent) = (number(&a[0], self)?, number(&a[1], self)?);
                Ok(Value::Number(base.powf(exponent)))
            }
            "Округлить" | "Пол" | "Потолок" => {
                arity(1)?;
                let value = number(&a[0], self)?;
                Ok(Value::Number(match n {
                    "Округлить" => value.round(),
                    "Пол" => value.floor(),
                    _ => value.ceil(),
                }))
            }
            "Тип" => {
                arity(1)?;
                Ok(Value::String(ty(&a[0]).to_owned()))
            }
            "Добавить" => {
                arity(2)?;
                if let Value::Array(v) = &a[0] {
                    v.borrow_mut().push(a[1].clone());
                    Ok(Value::Null)
                } else {
                    Err(self.err(&format!("Добавить ждёт массив, получено {}", ty(&a[0]))))
                }
            }
            "Вставить" => {
                arity(3)?;
                let Value::Array(array) = &a[0] else {
                    return Err(self.err(&format!("Вставить ждёт массив, получено {}", ty(&a[0]))));
                };
                let i = index(a[1].clone(), self)?;
                let mut array = array.borrow_mut();
                if i > array.len() {
                    return Err(self.err("Индекс вставки за пределами массива"));
                }
                array.insert(i, a[2].clone());
                Ok(Value::Null)
            }
            "Удалить" => {
                arity(2)?;
                let Value::Array(array) = &a[0] else {
                    return Err(self.err(&format!("Удалить ждёт массив, получено {}", ty(&a[0]))));
                };
                let i = index(a[1].clone(), self)?;
                let mut array = array.borrow_mut();
                if i >= array.len() {
                    return Err(self.err("Индекс удаления вне границ массива"));
                }
                Ok(array.remove(i))
            }
            "УдалитьПоследний" => {
                arity(1)?;
                if let Value::Array(v) = &a[0] {
                    Ok(v.borrow_mut().pop().unwrap_or(Value::Null))
                } else {
                    Err(self.err(&format!(
                        "УдалитьПоследний ждёт массив, получено {}",
                        ty(&a[0])
                    )))
                }
            }
            "Содержит" | "НачинаетсяС" | "ЗаканчиваетсяНа" => {
                arity(2)?;
                let (Value::String(text), Value::String(part)) = (&a[0], &a[1]) else {
                    return Err(self.err(&format!("{n} ждёт две строки")));
                };
                let result = match n {
                    "Содержит" => text.contains(part),
                    "НачинаетсяС" => text.starts_with(part),
                    _ => text.ends_with(part),
                };
                Ok(Value::Bool(result))
            }
            "Разделить" => {
                arity(2)?;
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
                arity(2)?;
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
                arity(3)?;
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
                arity(2)?;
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
                arity(3)?;
                let Value::String(text) = &a[0] else {
                    return Err(self.err("Подстрока ожидает строку первым аргументом"));
                };
                let start = index(a[1].clone(), self)?;
                let length = index(a[2].clone(), self)?;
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
                arity(1)?;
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
                arity(1)?;
                let path = path_argument(n, &a[0], self)?;
                std::fs::read_to_string(path)
                    .map(Value::String)
                    .map_err(|error| self.err(&format!("Не удалось прочитать файл: {error}")))
            }
            "ФайлЗаписать" | "ФайлДобавить" => {
                arity(2)?;
                let path = path_argument(n, &a[0], self)?;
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
                arity(1)?;
                let path = path_argument(n, &a[0], self)?;
                Ok(Value::Bool(path.is_file()))
            }
            "ФайлУдалить" => {
                arity(1)?;
                let path = path_argument(n, &a[0], self)?;
                std::fs::remove_file(path)
                    .map(|()| Value::Null)
                    .map_err(|error| self.err(&format!("Не удалось удалить файл: {error}")))
            }
            "Ввод" => {
                if a.len() > 1 {
                    return Err(self.err("Ввод принимает 0 или 1 аргумент"));
                }
                if let Some(prompt) = a.first() {
                    if let Some(console) = &self.console {
                        console
                            .prompt_tx
                            .send(prompt.to_string())
                            .map_err(|_| self.err("Консоль закрыта"))?;
                    } else {
                        print!("{prompt}");
                        io::stdout().flush().ok();
                    }
                } else if let Some(console) = &self.console {
                    console
                        .prompt_tx
                        .send(String::new())
                        .map_err(|_| self.err("Консоль закрыта"))?;
                }
                if let Some(console) = &self.console {
                    loop {
                        if self
                            .cancel
                            .as_ref()
                            .is_some_and(|flag| flag.load(Ordering::Relaxed))
                        {
                            return Err(self.err("Выполнение остановлено пользователем"));
                        }
                        match console
                            .answer_rx
                            .recv_timeout(std::time::Duration::from_millis(100))
                        {
                            Ok(input) => return Ok(Value::String(input.trim_end().to_owned())),
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(mpsc::RecvTimeoutError::Disconnected) => {
                                return Err(self.err("Консоль закрыта"));
                            }
                        }
                    }
                }
                let mut input = String::new();
                io::stdin()
                    .read_line(&mut input)
                    .map_err(|e| self.err(&format!("Ошибка ввода: {e}")))?;
                Ok(Value::String(input.trim_end().to_owned()))
            }
            "Случайное" => {
                arity(2)?;
                let (low, high) = (number(&a[0], self)?, number(&a[1], self)?);
                if !low.is_finite() || !high.is_finite() {
                    return Err(self.err("Случайное ожидает конечные границы"));
                }
                if low > high {
                    return Err(self.err("Случайное: нижняя граница больше верхней"));
                }
                let seed = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos() as u64;
                let fraction = seed as f64 / u64::MAX as f64;
                let value = if (high - low).is_finite() {
                    low + fraction * (high - low)
                } else {
                    low * (1.0 - fraction) + high * fraction
                };
                Ok(Value::Number(value.clamp(low, high)))
            }
            "Время" => {
                arity(0)?;
                Ok(Value::Number(
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs_f64(),
                ))
            }
            _ => Err(self.err("Неизвестная стандартная функция")),
        }
    }
    fn err(&self, m: &str) -> VmError {
        VmError {
            message: m.into(),
            line: self.at.0,
            column: self.at.1,
            start: self.span.0,
            end: self.span.1,
            source: self.source.clone(),
        }
    }
}
pub fn run(bytecode: Bytecode) -> Result<Vec<String>, VmError> {
    Vm::new(bytecode).run()
}
fn pop(s: &mut Vec<Value>, v: &Vm) -> Result<Value, VmError> {
    s.pop().ok_or_else(|| v.err("Переполнение стека байткода"))
}
fn take(s: &mut Vec<Value>, n: usize, v: &Vm) -> Result<Vec<Value>, VmError> {
    if s.len() < n {
        return Err(v.err("Переполнение стека байткода"));
    }
    Ok(s.split_off(s.len() - n))
}
fn truthy(v: &Value) -> bool {
    !matches!(v, Value::Null | Value::Bool(false))
}
fn ty(v: &Value) -> &'static str {
    match v {
        Value::Number(_) => "число",
        Value::String(_) => "строка",
        Value::Bool(_) => "логическое значение",
        Value::Null => "пустота",
        Value::Array(_) => "массив",
        Value::Function(..) | Value::Builtin(_) => "функция",
    }
}
fn index(v: Value, vm: &Vm) -> Result<usize, VmError> {
    match v {
        Value::Number(n) if n >= 0.0 && n.fract() == 0.0 && n <= usize::MAX as f64 => {
            Ok(n as usize)
        }
        _ => Err(vm.err("Индекс должен быть целым неотрицательным числом")),
    }
}
fn number(v: &Value, vm: &Vm) -> Result<f64, VmError> {
    if let Value::Number(n) = v {
        Ok(*n)
    } else {
        Err(vm.err(&format!("Ожидалось число, получено {}", ty(v))))
    }
}
fn path_argument(name: &str, value: &Value, vm: &Vm) -> Result<std::path::PathBuf, VmError> {
    match value {
        Value::String(path) => Ok(path.into()),
        _ => Err(vm.err(&format!("{name} ожидает путь-строку"))),
    }
}
fn binary(a: Value, o: Op, b: Value) -> Result<Value, String> {
    use Op::*;
    match o {
        Add => match (a, b) {
            (Value::Number(a), Value::Number(b)) => Ok(Value::Number(a + b)),
            (Value::String(a), b) => Ok(Value::String(a + b.to_string().as_str())),
            (a, Value::String(b)) => Ok(Value::String(a.to_string() + &b)),
            (a, b) => Err(format!(
                "Нельзя выполнить сложение для типов {} и {}",
                ty(&a),
                ty(&b)
            )),
        },
        Sub | Mul | Div | Mod => {
            let (a, b) = match (a, b) {
                (Value::Number(a), Value::Number(b)) => (a, b),
                (a, b) => {
                    return Err(format!(
                        "Нельзя выполнить арифметику для типов {} и {}",
                        ty(&a),
                        ty(&b)
                    ));
                }
            };
            if matches!(o, Div | Mod) && b == 0.0 {
                return Err("Деление на ноль".into());
            }
            Ok(Value::Number(match o {
                Sub => a - b,
                Mul => a * b,
                Div => a / b,
                _ => a % b,
            }))
        }
        Equal | NotEqual => {
            let eq = match (&a, &b) {
                (Value::Number(a), Value::Number(b)) => a == b,
                (Value::String(a), Value::String(b)) => a == b,
                (Value::Bool(a), Value::Bool(b)) => a == b,
                (Value::Null, Value::Null) => true,
                _ => false,
            };
            Ok(Value::Bool(if matches!(o, Equal) { eq } else { !eq }))
        }
        Greater | GreaterEqual | Less | LessEqual => {
            let ord = match (&a, &b) {
                (Value::Number(a), Value::Number(b)) => a.partial_cmp(b),
                (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
                (a, b) => {
                    return Err(format!(
                        "Нельзя выполнить сравнение для типов {} и {}",
                        ty(a),
                        ty(b)
                    ));
                }
            };
            Ok(Value::Bool(match o {
                Greater => ord.is_some_and(|x| x.is_gt()),
                GreaterEqual => ord.is_some_and(|x| x.is_ge()),
                Less => ord.is_some_and(|x| x.is_lt()),
                _ => ord.is_some_and(|x| x.is_le()),
            }))
        }
        _ => unreachable!(),
    }
}
