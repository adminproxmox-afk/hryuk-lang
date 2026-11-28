use crate::token::{Token, TokenKind};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}:{}", self.message, self.line, self.column)
    }
}

impl std::error::Error for LexError {}

pub struct Lexer {
    chars: Vec<char>,
    offsets: Vec<usize>,
    current: usize,
    line: usize,
    column: usize,
}

impl Lexer {
    pub fn new(source: &str) -> Self {
        let mut offsets: Vec<usize> = source.char_indices().map(|(offset, _)| offset).collect();
        offsets.push(source.len());
        Self {
            chars: source.chars().collect(),
            offsets,
            current: 0,
            line: 1,
            column: 1,
        }
    }

    pub fn tokenize(source: &str) -> Result<Vec<Token>, LexError> {
        Self::new(source).scan_tokens()
    }

    pub fn scan_tokens(mut self) -> Result<Vec<Token>, LexError> {
        let mut tokens = Vec::new();
        while !self.is_at_end() {
            let line = self.line;
            let column = self.column;
            let start = self.offset();
            let c = self.advance();
            let kind = match c {
                ' ' | '\t' | '\r' => continue,
                '\n' => {
                    tokens.push(Token::with_span(
                        TokenKind::Newline,
                        line,
                        column,
                        start,
                        self.offset(),
                    ));
                    continue;
                }
                '#' => {
                    while self.peek().is_some_and(|ch| ch != '\n') {
                        self.advance();
                    }
                    continue;
                }
                '(' => TokenKind::LeftParen,
                ')' => TokenKind::RightParen,
                ',' => TokenKind::Comma,
                '[' => TokenKind::LeftBracket,
                ']' => TokenKind::RightBracket,
                '+' => TokenKind::Plus,
                '-' => TokenKind::Minus,
                '*' => TokenKind::Star,
                '/' => TokenKind::Slash,
                '%' => TokenKind::Percent,
                '=' => {
                    if self.take('=') {
                        TokenKind::EqualEqual
                    } else {
                        TokenKind::Equal
                    }
                }
                '!' => {
                    if self.take('=') {
                        TokenKind::BangEqual
                    } else {
                        TokenKind::Bang
                    }
                }
                '>' => {
                    if self.take('=') {
                        TokenKind::GreaterEqual
                    } else {
                        TokenKind::Greater
                    }
                }
                '<' => {
                    if self.take('=') {
                        TokenKind::LessEqual
                    } else {
                        TokenKind::Less
                    }
                }
                '"' => {
                    let value = self.string(line, column)?;
                    tokens.push(Token::with_span(
                        TokenKind::String(value),
                        line,
                        column,
                        start,
                        self.offset(),
                    ));
                    continue;
                }
                ch if ch.is_ascii_digit() => {
                    let value = self.number(ch);
                    tokens.push(Token::with_span(
                        TokenKind::Number(value),
                        line,
                        column,
                        start,
                        self.offset(),
                    ));
                    continue;
                }
                ch if is_identifier_start(ch) => {
                    let ident = self.identifier(ch);
                    tokens.push(Token::with_span(
                        keyword(&ident).unwrap_or(TokenKind::Identifier(ident)),
                        line,
                        column,
                        start,
                        self.offset(),
                    ));
                    continue;
                }
                _ => {
                    return Err(LexError {
                        message: format!("Неожиданный символ {c:?}"),
                        line,
                        column,
                    });
                }
            };
            tokens.push(Token::with_span(kind, line, column, start, self.offset()));
        }
        let end = self.offset();
        tokens.push(Token::with_span(
            TokenKind::Eof,
            self.line,
            self.column,
            end,
            end,
        ));
        Ok(tokens)
    }

    fn string(&mut self, start_line: usize, start_column: usize) -> Result<String, LexError> {
        let mut value = String::new();
        while self.peek().is_some() {
            match self.advance() {
                '"' => return Ok(value),
                '\n' => value.push('\n'),
                '\\' => {
                    let Some(escaped) = self.peek() else { break };
                    self.advance();
                    value.push(match escaped {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '0' => '\0',
                        '"' => '"',
                        '\\' => '\\',
                        other => {
                            return Err(LexError {
                                message: format!("Неизвестная escape-последовательность \\{other}"),
                                line: self.line,
                                column: self.column - 1,
                            });
                        }
                    });
                }
                other => value.push(other),
            }
        }
        Err(LexError {
            message: "Unterminated string".into(),
            line: start_line,
            column: start_column,
        })
    }

    fn number(&mut self, first: char) -> String {
        let mut value = String::from(first);
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            value.push(self.advance());
        }
        if self.peek() == Some('.') && self.peek_next().is_some_and(|c| c.is_ascii_digit()) {
            value.push(self.advance());
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                value.push(self.advance());
            }
        }
        value
    }

    fn identifier(&mut self, first: char) -> String {
        let mut value = String::from(first);
        while self.peek().is_some_and(is_identifier_continue) {
            value.push(self.advance());
        }
        value
    }

    fn take(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.advance();
            true
        } else {
            false
        }
    }
    fn peek(&self) -> Option<char> {
        self.chars.get(self.current).copied()
    }
    fn peek_next(&self) -> Option<char> {
        self.chars.get(self.current + 1).copied()
    }
    fn is_at_end(&self) -> bool {
        self.current >= self.chars.len()
    }
    fn offset(&self) -> usize {
        self.offsets[self.current]
    }
    fn advance(&mut self) -> char {
        let ch = self.chars[self.current];
        self.current += 1;
        if ch == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        ch
    }
}

fn is_identifier_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}
fn is_identifier_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn keyword(s: &str) -> Option<TokenKind> {
    Some(match s {
        "КРИК" => TokenKind::Print,
        "ЧЕЛ" => TokenKind::Let,
        "ЕСЛИ" => TokenKind::If,
        "ТОГДА" => TokenKind::Then,
        "ИНАЧЕ" => TokenKind::Else,
        "ПОКА" => TokenKind::While,
        "ДЛЯ" => TokenKind::For,
        "КАЖДОГО" => TokenKind::Each,
        "В" => TokenKind::In,
        "ОТ" => TokenKind::From,
        "ДО" => TokenKind::To,
        "ФУНКЦИЯ" => TokenKind::Function,
        "ВЕРНИ" => TokenKind::Return,
        "КОНЕЦ" => TokenKind::End,
        "АХУЕТЬ" => TokenKind::Assert,
        "ПЕРЕПОЛОХ" => TokenKind::Error,
        "ПОПЫТКА" => TokenKind::Try,
        "СПАСАЙСЯ" => TokenKind::Catch,
        "НАЧАЛЬНИК" => TokenKind::ProgramEnd,
        "ИМПОРТ" => TokenKind::Import,
        "ПРЕРВИ" => TokenKind::Break,
        "ПРОДОЛЖАЙ" => TokenKind::Continue,
        "ИСТИНА" => TokenKind::True,
        "ЛОЖЬ" => TokenKind::False,
        "ПУСТО" => TokenKind::Null,
        "И" => TokenKind::And,
        "ИЛИ" => TokenKind::Or,
        "НЕ" => TokenKind::Not,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexes_keywords_unicode_identifiers_and_operators() {
        let tokens = Lexer::tokenize("ЧЕЛ счётчик = 12.5\nКРИК счётчик >= 10 И НЕ ЛОЖЬ").unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Let);
        assert_eq!(tokens[1].kind, TokenKind::Identifier("счётчик".into()));
        assert_eq!(tokens[3].kind, TokenKind::Number("12.5".into()));
        assert_eq!(tokens[5].kind, TokenKind::Print);
        assert_eq!(tokens[7].kind, TokenKind::GreaterEqual);
        assert_eq!(tokens[9].kind, TokenKind::And);
        assert_eq!(tokens[10].kind, TokenKind::Not);
        assert_eq!(tokens.last().unwrap().kind, TokenKind::Eof);
    }

    #[test]
    fn handles_escaped_strings_and_comments() {
        let tokens = Lexer::tokenize("КРИК \"привет\\nмир\" # ignored\n").unwrap();
        assert_eq!(tokens[1].kind, TokenKind::String("привет\nмир".into()));
        assert_eq!(tokens[2].kind, TokenKind::Newline);
        assert_eq!(tokens.len(), 4);
    }

    #[test]
    fn reports_invalid_input_with_location() {
        let error = Lexer::tokenize("\n@").unwrap_err();
        assert_eq!((error.line, error.column), (2, 1));
        assert!(Lexer::tokenize("\"no end").is_err());
    }
}
