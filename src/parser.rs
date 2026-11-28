use crate::token::{SourceSpan, Token, TokenKind};
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Located {
        expression: Box<Expr>,
        span: SourceSpan,
    },
    Literal(Literal),
    Variable(String),
    Array(Vec<Expr>),
    Unary {
        op: TokenKind,
        right: Box<Expr>,
    },
    Binary {
        left: Box<Expr>,
        op: TokenKind,
        right: Box<Expr>,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    Index {
        array: Box<Expr>,
        index: Box<Expr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Number(f64),
    String(String),
    Boolean(bool),
    Null,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub line: usize,
    pub column: usize,
    pub span: SourceSpan,
    pub source: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    Print(Expr),
    Let(String, Option<Expr>),
    Assign(String, Expr),
    AssignIndex(String, Expr, Expr),
    If {
        condition: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Vec<Stmt>,
    },
    While {
        condition: Expr,
        body: Vec<Stmt>,
    },
    For {
        variable: String,
        start: Expr,
        end: Expr,
        body: Vec<Stmt>,
    },
    ForEach {
        variable: String,
        iterable: Expr,
        body: Vec<Stmt>,
    },
    Function {
        name: String,
        params: Vec<String>,
        body: Vec<Stmt>,
    },
    Return(Option<Expr>),
    Break,
    Continue,
    Assert(Expr),
    Throw(Expr),
    Try {
        body: Vec<Stmt>,
        name: String,
        handler: Vec<Stmt>,
    },
    EndProgram,
    Import(String),
    Expression(Expr),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}
impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}:{}", self.message, self.line, self.column)
    }
}
impl std::error::Error for ParseError {}

pub struct Parser {
    tokens: Vec<Token>,
    current: usize,
}
impl Parser {
    pub fn new(mut tokens: Vec<Token>) -> Self {
        if !tokens
            .last()
            .is_some_and(|token| token.kind == TokenKind::Eof)
        {
            let (line, column) = tokens
                .last()
                .map_or((1, 1), |token| (token.line, token.column + 1));
            let end = tokens.last().map_or(0, |token| token.span.end);
            tokens.push(Token::with_span(TokenKind::Eof, line, column, end, end));
        }
        Self { tokens, current: 0 }
    }
    pub fn parse(mut self) -> Result<Vec<Stmt>, ParseError> {
        let mut statements = Vec::new();
        self.skip_newlines();
        while !self.check(&TokenKind::Eof) {
            let before = self.current;
            match self.statement() {
                Ok(stmt) => statements.push(stmt),
                Err(error) => {
                    self.synchronize();
                    if self.current == before {
                        self.advance();
                    }
                    return Err(error);
                }
            }
            self.require_line_end()?;
            self.skip_newlines();
        }
        Ok(statements)
    }

    fn statement(&mut self) -> Result<Stmt, ParseError> {
        let start = self.peek().clone();
        let kind = self.statement_inner()?;
        let end = self.previous().span.end;
        Ok(Stmt {
            kind,
            line: start.line,
            column: start.column,
            span: SourceSpan {
                start: start.span.start,
                end,
                line: start.line,
                column: start.column,
            },
            source: None,
        })
    }

    fn statement_inner(&mut self) -> Result<StmtKind, ParseError> {
        if self.take(&TokenKind::Print) {
            return Ok(StmtKind::Print(self.expression()?));
        }
        if self.take(&TokenKind::Let) {
            let name = self.identifier("После ЧЕЛ ожидалось имя переменной")?;
            return Ok(StmtKind::Let(
                name,
                if self.take(&TokenKind::Equal) {
                    Some(self.expression()?)
                } else {
                    None
                },
            ));
        }
        if self.take(&TokenKind::If) {
            let condition = self.expression()?;
            self.consume(&TokenKind::Then, "После условия ожидалось ТОГДА")?;
            self.require_line_end()?;
            let then_branch = self.block(&[TokenKind::Else, TokenKind::End])?;
            let else_branch = if self.take(&TokenKind::Else) {
                self.require_line_end()?;
                self.block(&[TokenKind::End])?
            } else {
                Vec::new()
            };
            self.consume(&TokenKind::End, "После ЕСЛИ ожидалось КОНЕЦ")?;
            return Ok(StmtKind::If {
                condition,
                then_branch,
                else_branch,
            });
        }
        if self.take(&TokenKind::While) {
            let condition = self.expression()?;
            self.require_line_end()?;
            let body = self.block(&[TokenKind::End])?;
            self.consume(&TokenKind::End, "После ПОКА ожидалось КОНЕЦ")?;
            return Ok(StmtKind::While { condition, body });
        }
        if self.take(&TokenKind::For) {
            if self.take(&TokenKind::Each) {
                let variable = self.identifier("ДЛЯ КАЖДОГО ожидает имя элемента")?;
                self.consume(&TokenKind::In, "ДЛЯ КАЖДОГО ожидает В перед массивом")?;
                let iterable = self.expression()?;
                self.require_line_end()?;
                let body = self.block(&[TokenKind::End])?;
                self.consume(&TokenKind::End, "Ожидался КОНЕЦ после ДЛЯ КАЖДОГО")?;
                return Ok(StmtKind::ForEach {
                    variable,
                    iterable,
                    body,
                });
            }
            let variable = self.identifier("ДЛЯ ожидает имя счётчика")?;
            self.consume(&TokenKind::From, "ДЛЯ ожидает ОТ после счётчика")?;
            let start = self.expression()?;
            self.consume(&TokenKind::To, "ДЛЯ ожидает ДО после начального значения")?;
            let end = self.expression()?;
            self.require_line_end()?;
            let body = self.block(&[TokenKind::End])?;
            self.consume(&TokenKind::End, "Ожидался КОНЕЦ после ДЛЯ")?;
            return Ok(StmtKind::For {
                variable,
                start,
                end,
                body,
            });
        }
        if self.take(&TokenKind::Function) {
            let name = self.identifier("Ожидалось имя функции")?;
            self.consume(
                &TokenKind::LeftParen,
                "После имени функции ожидалась открывающая скобка",
            )?;
            let mut params = Vec::new();
            if !self.check(&TokenKind::RightParen) {
                loop {
                    params.push(self.identifier("Ожидалось имя параметра")?);
                    if !self.take(&TokenKind::Comma) {
                        break;
                    }
                }
            }
            self.consume(
                &TokenKind::RightParen,
                "После параметров ожидалась закрывающая скобка",
            )?;
            self.require_line_end()?;
            let body = self.block(&[TokenKind::End])?;
            self.consume(&TokenKind::End, "После ФУНКЦИЯ ожидалось КОНЕЦ")?;
            return Ok(StmtKind::Function { name, params, body });
        }
        if self.take(&TokenKind::Return) {
            return Ok(StmtKind::Return(if self.at_line_end() {
                None
            } else {
                Some(self.expression()?)
            }));
        }
        if self.take(&TokenKind::Break) {
            return Ok(StmtKind::Break);
        }
        if self.take(&TokenKind::Continue) {
            return Ok(StmtKind::Continue);
        }
        if self.take(&TokenKind::Assert) {
            return Ok(StmtKind::Assert(self.expression()?));
        }
        if self.take(&TokenKind::Error) {
            return Ok(StmtKind::Throw(self.expression()?));
        }
        if self.take(&TokenKind::ProgramEnd) {
            return Ok(StmtKind::EndProgram);
        }
        if self.take(&TokenKind::Import) {
            let path = match self.advance().kind.clone() {
                TokenKind::String(path) => path,
                _ => return Err(self.error("ИМПОРТ ожидает путь в строке")),
            };
            return Ok(StmtKind::Import(path));
        }
        if self.take(&TokenKind::Try) {
            self.require_line_end()?;
            let body = self.block(&[TokenKind::Catch, TokenKind::End])?;
            self.consume(&TokenKind::Catch, "В обработчике ошибки ожидалось СПАСАЙСЯ")?;
            let name = self.identifier("После СПАСАЙСЯ ожидалось имя переменной ошибки")?;
            self.require_line_end()?;
            let handler = self.block(&[TokenKind::End])?;
            self.consume(&TokenKind::End, "После СПАСАЙСЯ ожидалось КОНЕЦ")?;
            return Ok(StmtKind::Try {
                body,
                name,
                handler,
            });
        }
        if matches!(self.peek().kind, TokenKind::Identifier(_)) {
            let saved = self.current;
            let name = self.identifier("Ожидалось имя переменной")?;
            if self.take(&TokenKind::LeftBracket) {
                let index = self.expression()?;
                self.consume(
                    &TokenKind::RightBracket,
                    "После индекса ожидалась закрывающая квадратная скобка",
                )?;
                if self.take(&TokenKind::Equal) {
                    return Ok(StmtKind::AssignIndex(name, index, self.expression()?));
                }
            } else if self.take(&TokenKind::Equal) {
                return Ok(StmtKind::Assign(name, self.expression()?));
            }
            self.current = saved;
        }
        Ok(StmtKind::Expression(self.expression()?))
    }

    fn block(&mut self, stops: &[TokenKind]) -> Result<Vec<Stmt>, ParseError> {
        let mut body = Vec::new();
        self.skip_newlines();
        while !self.check(&TokenKind::Eof) && !stops.iter().any(|k| self.check(k)) {
            let before = self.current;
            body.push(self.statement()?);
            self.require_line_end()?;
            if self.current == before {
                return Err(self.error("Не удалось разобрать инструкцию"));
            }
            self.skip_newlines();
        }
        Ok(body)
    }

    fn expression(&mut self) -> Result<Expr, ParseError> {
        let start = self.peek().clone();
        let expression = self.or()?;
        let end = self.previous().span.end;
        Ok(Expr::Located {
            expression: Box::new(expression),
            span: SourceSpan {
                start: start.span.start,
                end,
                line: start.line,
                column: start.column,
            },
        })
    }
    fn or(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.and()?;
        while self.take(&TokenKind::Or) {
            let r = self.and()?;
            e = Self::binary(e, TokenKind::Or, r);
        }
        Ok(e)
    }
    fn and(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.equality()?;
        while self.take(&TokenKind::And) {
            let r = self.equality()?;
            e = Self::binary(e, TokenKind::And, r);
        }
        Ok(e)
    }
    fn equality(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.comparison()?;
        while self.take(&TokenKind::EqualEqual) || self.take(&TokenKind::BangEqual) {
            let op = self.previous().kind.clone();
            let r = self.comparison()?;
            e = Self::binary(e, op, r);
        }
        Ok(e)
    }
    fn comparison(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.term()?;
        while self.take(&TokenKind::Greater)
            || self.take(&TokenKind::GreaterEqual)
            || self.take(&TokenKind::Less)
            || self.take(&TokenKind::LessEqual)
        {
            let op = self.previous().kind.clone();
            let r = self.term()?;
            e = Self::binary(e, op, r);
        }
        Ok(e)
    }
    fn term(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.factor()?;
        while self.take(&TokenKind::Plus) || self.take(&TokenKind::Minus) {
            let op = self.previous().kind.clone();
            let r = self.factor()?;
            e = Self::binary(e, op, r);
        }
        Ok(e)
    }
    fn factor(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.unary()?;
        while self.take(&TokenKind::Star)
            || self.take(&TokenKind::Slash)
            || self.take(&TokenKind::Percent)
        {
            let op = self.previous().kind.clone();
            let r = self.unary()?;
            e = Self::binary(e, op, r);
        }
        Ok(e)
    }
    fn unary(&mut self) -> Result<Expr, ParseError> {
        if self.take(&TokenKind::Bang) || self.take(&TokenKind::Minus) || self.take(&TokenKind::Not)
        {
            let op = self.previous().kind.clone();
            return Ok(Expr::Unary {
                op,
                right: Box::new(self.unary()?),
            });
        }
        self.postfix()
    }
    fn postfix(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.primary()?;
        loop {
            if self.take(&TokenKind::LeftParen) {
                let mut args = Vec::new();
                if !self.check(&TokenKind::RightParen) {
                    loop {
                        args.push(self.expression()?);
                        if !self.take(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.consume(
                    &TokenKind::RightParen,
                    "После аргументов ожидалась закрывающая скобка",
                )?;
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args,
                };
            } else if self.take(&TokenKind::LeftBracket) {
                let index = self.expression()?;
                self.consume(
                    &TokenKind::RightBracket,
                    "После индекса ожидалась закрывающая квадратная скобка",
                )?;
                expr = Expr::Index {
                    array: Box::new(expr),
                    index: Box::new(index),
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }
    fn primary(&mut self) -> Result<Expr, ParseError> {
        let token = self.advance().clone();
        Ok(match token.kind {
            TokenKind::Number(s) => {
                Expr::Literal(Literal::Number(s.parse().map_err(|_| ParseError {
                    message: "Некорректное числовое значение".into(),
                    line: token.line,
                    column: token.column,
                })?))
            }
            TokenKind::String(s) => Expr::Literal(Literal::String(s)),
            TokenKind::True => Expr::Literal(Literal::Boolean(true)),
            TokenKind::False => Expr::Literal(Literal::Boolean(false)),
            TokenKind::Null => Expr::Literal(Literal::Null),
            TokenKind::Identifier(name) => Expr::Located {
                expression: Box::new(Expr::Variable(name)),
                span: SourceSpan {
                    start: token.span.start,
                    end: token.span.end,
                    line: token.line,
                    column: token.column,
                },
            },
            TokenKind::LeftParen => {
                let e = self.expression()?;
                self.consume(
                    &TokenKind::RightParen,
                    "После выражения ожидалась закрывающая скобка",
                )?;
                e
            }
            TokenKind::LeftBracket => {
                let mut items = Vec::new();
                if !self.check(&TokenKind::RightBracket) {
                    loop {
                        items.push(self.expression()?);
                        if !self.take(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.consume(
                    &TokenKind::RightBracket,
                    "После элементов массива ожидалась закрывающая квадратная скобка",
                )?;
                Expr::Array(items)
            }
            _ => {
                return Err(ParseError {
                    message: "Ожидалось выражение".into(),
                    line: token.line,
                    column: token.column,
                });
            }
        })
    }
    fn binary(l: Expr, op: TokenKind, r: Expr) -> Expr {
        Expr::Binary {
            left: Box::new(l),
            op,
            right: Box::new(r),
        }
    }
    fn identifier(&mut self, message: &str) -> Result<String, ParseError> {
        match self.advance().kind.clone() {
            TokenKind::Identifier(s) => Ok(s),
            _ => Err(self.error(message)),
        }
    }
    fn require_line_end(&mut self) -> Result<(), ParseError> {
        if self.take(&TokenKind::Newline)
            || self.check(&TokenKind::Eof)
            || self.check(&TokenKind::End)
            || self.check(&TokenKind::Else)
            || self.check(&TokenKind::Catch)
        {
            Ok(())
        } else {
            Err(self.error("Ожидался конец инструкции или перенос строки"))
        }
    }
    fn at_line_end(&self) -> bool {
        self.check(&TokenKind::Newline)
            || self.check(&TokenKind::Eof)
            || self.check(&TokenKind::End)
            || self.check(&TokenKind::Else)
            || self.check(&TokenKind::Catch)
    }
    fn skip_newlines(&mut self) {
        while self.take(&TokenKind::Newline) {}
    }
    fn consume(&mut self, k: &TokenKind, msg: &str) -> Result<(), ParseError> {
        if self.take(k) {
            Ok(())
        } else {
            Err(self.error(msg))
        }
    }
    fn take(&mut self, k: &TokenKind) -> bool {
        if self.check(k) {
            self.advance();
            true
        } else {
            false
        }
    }
    fn check(&self, k: &TokenKind) -> bool {
        std::mem::discriminant(&self.peek().kind) == std::mem::discriminant(k)
    }
    fn peek(&self) -> &Token {
        &self.tokens[self.current.min(self.tokens.len() - 1)]
    }
    fn previous(&self) -> &Token {
        &self.tokens[self.current - 1]
    }
    fn advance(&mut self) -> &Token {
        if !self.check(&TokenKind::Eof) {
            self.current += 1;
            self.previous_or_current()
        } else {
            self.peek()
        }
    }
    fn previous_or_current(&self) -> &Token {
        &self.tokens[self.current.saturating_sub(1)]
    }
    fn error(&self, msg: &str) -> ParseError {
        ParseError {
            message: msg.into(),
            line: self.peek().line,
            column: self.peek().column,
        }
    }
    fn synchronize(&mut self) {
        while !self.check(&TokenKind::Eof) {
            if self.current > 0 && self.previous().kind == TokenKind::Newline {
                return;
            }
            self.advance();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lexer;
    fn parse(s: &str) -> Vec<Stmt> {
        Parser::new(Lexer::tokenize(s).unwrap()).parse().unwrap()
    }
    #[test]
    fn parses_precedence_and_nested_blocks() {
        let ast = parse("ЧЕЛ x = 1 + 2 * 3\nЕСЛИ x > 2 ТОГДА\nКРИК x\nИНАЧЕ\nКРИК 0\nКОНЕЦ");
        assert_eq!(ast.len(), 2);
    }
    #[test]
    fn parses_functions_arrays_and_calls() {
        let ast = parse("ФУНКЦИЯ f(x)\nВЕРНИ x\nКОНЕЦ\nЧЕЛ a = f([1, 2][0])");
        assert_eq!(ast.len(), 2);
    }

    #[test]
    fn malformed_first_statement_returns_error_without_panicking() {
        let tokens = Lexer::tokenize("=").unwrap();
        let error = Parser::new(tokens).parse().unwrap_err();
        assert_eq!((error.line, error.column), (1, 1));
    }

    #[test]
    fn accepts_empty_or_unterminated_token_streams() {
        assert!(Parser::new(Vec::new()).parse().unwrap().is_empty());
        let tokens = Lexer::tokenize("ЧЕЛ x = 1").unwrap();
        assert_eq!(
            Parser::new(tokens[..tokens.len() - 1].to_vec())
                .parse()
                .unwrap()
                .len(),
            1
        );
    }
}
