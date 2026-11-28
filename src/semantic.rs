use crate::parser::{Expr, Stmt, StmtKind};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticError {
    pub message: String,
    pub line: usize,
    pub column: usize,
    pub length: usize,
    pub source: Option<std::path::PathBuf>,
}
impl fmt::Display for SemanticError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}:{}", self.message, self.line, self.column)
    }
}
impl std::error::Error for SemanticError {}

#[derive(Default)]
pub struct Analyzer {
    scopes: Vec<Vec<String>>,
    loops: usize,
    functions: usize,
    current_source: Option<std::path::PathBuf>,
}
impl Analyzer {
    pub fn analyze(statements: &[Stmt]) -> Result<(), SemanticError> {
        let mut analyzer = Self::default();
        analyzer.push_scope();
        for name in [
            "Длина",
            "Строка",
            "Число",
            "Абсолютное",
            "Минимум",
            "Максимум",
            "Округлить",
            "Пол",
            "Потолок",
            "Тип",
            "Случайное",
            "Время",
            "Ввод",
            "Добавить",
            "УдалитьПоследний",
            "Содержит",
            "НачинаетсяС",
            "ЗаканчиваетсяНа",
            "Разделить",
            "Объединить",
            "Заменить",
            "Найти",
            "ВерхнийРегистр",
            "НижнийРегистр",
            "Обрезать",
            "ФайлЧитать",
            "ФайлЗаписать",
            "ФайлДобавить",
            "ФайлСуществует",
            "ФайлУдалить",
        ] {
            analyzer.declare(name);
        }
        analyzer.block(statements)
    }

    fn block(&mut self, statements: &[Stmt]) -> Result<(), SemanticError> {
        for stmt in statements {
            match &stmt.kind {
                StmtKind::Let(name, _) | StmtKind::Function { name, .. } => self.declare(name),
                _ => {}
            }
        }
        for stmt in statements {
            self.statement(stmt)?;
        }
        Ok(())
    }
    fn statement(&mut self, stmt: &Stmt) -> Result<(), SemanticError> {
        let previous_source = self.current_source.clone();
        self.current_source.clone_from(&stmt.source);
        let result = self.statement_inner(stmt);
        self.current_source = previous_source;
        result
    }

    fn statement_inner(&mut self, stmt: &Stmt) -> Result<(), SemanticError> {
        let at = (stmt.line, stmt.column);
        match &stmt.kind {
            StmtKind::Print(x)
            | StmtKind::Expression(x)
            | StmtKind::Assert(x)
            | StmtKind::Throw(x) => self.expr(x, at)?,
            StmtKind::Let(_name, value) => {
                if let Some(x) = value {
                    self.expr(x, at)?
                }
            }
            StmtKind::Assign(name, value) => {
                self.expr(value, at)?;
                self.require(name, at)?
            }
            StmtKind::AssignIndex(name, index, value) => {
                self.expr(index, at)?;
                self.expr(value, at)?;
                self.require(name, at)?;
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.expr(condition, at)?;
                self.push_scope();
                let r = self.block(then_branch);
                self.pop_scope();
                r?;
                self.push_scope();
                let r = self.block(else_branch);
                self.pop_scope();
                r?;
            }
            StmtKind::While { condition, body } => {
                self.expr(condition, at)?;
                self.loops += 1;
                self.push_scope();
                let r = self.block(body);
                self.pop_scope();
                self.loops -= 1;
                r?;
            }
            StmtKind::For {
                variable,
                start,
                end,
                body,
            } => {
                self.expr(start, at)?;
                self.expr(end, at)?;
                self.loops += 1;
                self.push_scope();
                self.declare(variable);
                let r = self.block(body);
                self.pop_scope();
                self.loops -= 1;
                r?;
            }
            StmtKind::ForEach {
                variable,
                iterable,
                body,
            } => {
                self.expr(iterable, at)?;
                self.loops += 1;
                self.push_scope();
                self.declare(variable);
                let r = self.block(body);
                self.pop_scope();
                self.loops -= 1;
                r?;
            }
            StmtKind::Function { name, params, body } => {
                self.declare(name);
                self.functions += 1;
                let outer_loops = std::mem::replace(&mut self.loops, 0);
                self.push_scope();
                for param in params {
                    self.declare(param)
                }
                let r = self.block(body);
                self.pop_scope();
                self.functions -= 1;
                self.loops = outer_loops;
                r?;
            }
            StmtKind::Return(value) => {
                if self.functions == 0 {
                    return Err(self.error("ВЕРНИ допустим только внутри функции", at));
                }
                if let Some(x) = value {
                    self.expr(x, at)?
                }
            }
            StmtKind::Break | StmtKind::Continue if self.loops == 0 => {
                return Err(self.error("ПРЕРВИ и ПРОДОЛЖАЙ допустимы только внутри цикла", at));
            }
            StmtKind::Try {
                body,
                name,
                handler,
            } => {
                self.push_scope();
                let r = self.block(body);
                self.pop_scope();
                r?;
                self.push_scope();
                self.declare(name);
                let r = self.block(handler);
                self.pop_scope();
                r?;
            }
            StmtKind::Break | StmtKind::Continue | StmtKind::EndProgram => {}
            StmtKind::Import(_) => {
                return Err(self.error("ИМПОРТ не был разрешён загрузчиком модулей", at));
            }
        }
        Ok(())
    }
    fn expr(&self, x: &Expr, at: (usize, usize)) -> Result<(), SemanticError> {
        match x {
            Expr::Located { expression, span } => {
                self.expr(expression, (span.line, span.column))?
            }
            Expr::Literal(_) => {}
            Expr::Variable(n) => self.require(n, at)?,
            Expr::Array(items) => {
                for item in items {
                    self.expr(item, at)?
                }
            }
            Expr::Unary { right, .. } => self.expr(right, at)?,
            Expr::Binary { left, right, .. } => {
                self.expr(left, at)?;
                self.expr(right, at)?
            }
            Expr::Call { callee, args } => {
                self.expr(callee, at)?;
                for arg in args {
                    self.expr(arg, at)?
                }
            }
            Expr::Index { array, index } => {
                self.expr(array, at)?;
                self.expr(index, at)?
            }
        }
        Ok(())
    }
    fn push_scope(&mut self) {
        self.scopes.push(Vec::new())
    }
    fn pop_scope(&mut self) {
        self.scopes.pop();
    }
    fn declare(&mut self, name: &str) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(name.into())
        }
    }
    fn require(&self, name: &str, at: (usize, usize)) -> Result<(), SemanticError> {
        if self
            .scopes
            .iter()
            .rev()
            .any(|scope| scope.iter().any(|n| n == name))
        {
            Ok(())
        } else {
            Err(self.error_range(
                &format!("Переменная '{name}' не объявлена"),
                at,
                name.chars().count(),
            ))
        }
    }
    fn error(&self, message: &str, at: (usize, usize)) -> SemanticError {
        SemanticError {
            message: message.into(),
            line: at.0,
            column: at.1,
            length: 1,
            source: self.current_source.clone(),
        }
    }

    fn error_range(&self, message: &str, at: (usize, usize), length: usize) -> SemanticError {
        SemanticError {
            message: message.into(),
            line: at.0,
            column: at.1,
            length,
            source: self.current_source.clone(),
        }
    }
}
