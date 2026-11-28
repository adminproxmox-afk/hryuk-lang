pub const KEYWORD_NAMES: &[&str] = &[
    "КРИК",
    "ЧЕЛ",
    "ЕСЛИ",
    "ТОГДА",
    "ИНАЧЕ",
    "КОНЕЦ",
    "ПОКА",
    "ДЛЯ",
    "КАЖДОГО",
    "В",
    "ОТ",
    "ДО",
    "ФУНКЦИЯ",
    "ВЕРНИ",
    "ПРЕРВИ",
    "ПРОДОЛЖАЙ",
    "АХУЕТЬ",
    "ПЕРЕПОЛОХ",
    "ПОПЫТКА",
    "СПАСАЙСЯ",
    "НАЧАЛЬНИК",
    "ИМПОРТ",
    "И",
    "ИЛИ",
    "НЕ",
    "ИСТИНА",
    "ЛОЖЬ",
    "ПУСТО",
];

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Identifier(String),
    Number(String),
    String(String),
    Print,
    Let,
    If,
    Then,
    Else,
    While,
    For,
    Each,
    In,
    From,
    To,
    Function,
    Return,
    End,
    Assert,
    Error,
    Try,
    Catch,
    ProgramEnd,
    Import,
    Break,
    Continue,
    True,
    False,
    Null,
    And,
    Or,
    Not,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Equal,
    EqualEqual,
    Bang,
    BangEqual,
    Greater,
    GreaterEqual,
    Less,
    LessEqual,
    LeftParen,
    RightParen,
    Comma,
    LeftBracket,
    RightBracket,
    Newline,
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
    pub column: usize,
    pub span: SourceSpan,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SourceSpan {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}

impl Token {
    pub fn new(kind: TokenKind, line: usize, column: usize) -> Self {
        Self {
            kind,
            line,
            column,
            span: SourceSpan {
                start: 0,
                end: 0,
                line,
                column,
            },
        }
    }
    pub fn with_span(
        kind: TokenKind,
        line: usize,
        column: usize,
        start: usize,
        end: usize,
    ) -> Self {
        Self {
            kind,
            line,
            column,
            span: SourceSpan {
                start,
                end,
                line,
                column,
            },
        }
    }
}
