use hryuk::{Interpreter, Lexer, Parser};
use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    process::ExitCode,
};

const BANNER: &str = " _   _ ____  __   __ _   _ _  __\n| | | |  _ \\ \\ \\ / /| | | | |/ /\n| |_| | |_) | \\ V / | |_| | ' /\n|  _  |  _ <   | |  |  _  |  <\n|_| |_|_| \\_\\  |_|  |_| |_|\\_\\\n\nHIGHLY RIDICULOUS LANGUAGE\n       HRYUK v0.1.0";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("version") | Some("--version") | Some("-V") => {
            println!("hryuk {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("help") | Some("--help") | Some("-h") | None => {
            print_help();
            ExitCode::SUCCESS
        }
        Some("repl") => repl(),
        Some(command @ ("run" | "tokens" | "ast")) => {
            let path = args.get(1).filter(|p| p.as_str() != "--no-animation");
            let Some(path) = path else {
                eprintln!("Команда {command} требует путь к .hryk файлу");
                return ExitCode::from(2);
            };
            let source = match fs::read_to_string(path) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("Не удалось прочитать {path}: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let tokens = match Lexer::tokenize(&source) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!(
                        "Lexer error: {e}\n{}",
                        source.lines().nth(e.line.saturating_sub(1)).unwrap_or("")
                    );
                    return ExitCode::FAILURE;
                }
            };
            match command {
                "tokens" => {
                    for t in tokens {
                        println!("{}:{}\t{:?}", t.line, t.column, t.kind);
                    }
                    ExitCode::SUCCESS
                }
                "ast" => match Parser::new(tokens).parse() {
                    Ok(ast) => {
                        println!("{ast:#?}");
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("Parser error: {e}");
                        ExitCode::FAILURE
                    }
                },
                _ => match Parser::new(tokens).parse() {
                    Ok(ast) => {
                        let mut interpreter = Interpreter::new();
                        match interpreter.interpret(&ast) {
                            Ok(lines) => {
                                for line in lines {
                                    println!("{line}");
                                }
                                ExitCode::SUCCESS
                            }
                            Err(e) => {
                                eprintln!(
                                    "Runtime error: {e}\n{}",
                                    source.lines().nth(e.line.saturating_sub(1)).unwrap_or("")
                                );
                                ExitCode::FAILURE
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!(
                            "Parser error: {e}\n{}",
                            source.lines().nth(e.line.saturating_sub(1)).unwrap_or("")
                        );
                        ExitCode::FAILURE
                    }
                },
            }
        }
        Some(other) => {
            eprintln!("Неизвестная команда: {other}\nИспользуй `hryuk help`.");
            ExitCode::from(2)
        }
    }
}

fn print_help() {
    println!(
        "HRYUK — интерпретируемый язык программирования\n\nИспользование:\n  hryuk run <файл.hryk>       Выполнить программу\n  hryuk tokens <файл.hryk>    Показать токены\n  hryuk ast <файл.hryk>       Показать AST\n  hryuk repl                  Открыть REPL\n  hryuk version               Показать версию\n  hryuk help                  Показать справку\n\nФлаг --no-animation принимается для совместимости (анимации не включены)."
    );
}

fn repl() -> ExitCode {
    let interactive = io::stdout().is_terminal();
    if interactive {
        println!(
            "\x1b[95m{BANNER}\x1b[0m\n\nДобро пожаловать в ХРЮК. Команды: :quit, :clear, :help"
        );
    }
    let stdin = io::stdin();
    let mut interpreter = Interpreter::new();
    let mut line = String::new();
    loop {
        if interactive {
            print!("\x1b[92m>>> \x1b[0m");
        } else {
            print!(">>> ");
        }
        if io::stdout().flush().is_err() {
            return ExitCode::FAILURE;
        }
        line.clear();
        match stdin.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => {
                eprintln!("Ошибка чтения: {e}");
                return ExitCode::FAILURE;
            }
        }
        let input = line.trim();
        match input {
            ":quit" | ":q" | "выход" => break,
            ":clear" | ":cls" => {
                print!("\x1b[2J\x1b[H");
                continue;
            }
            ":help" => {
                println!(
                    "Введите выражение или инструкцию; :quit — выход, :clear — очистить экран."
                );
                continue;
            }
            "" => continue,
            _ => {}
        }
        let tokens = match Lexer::tokenize(input) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("Lexer error: {e}");
                continue;
            }
        };
        let parsed = Parser::new(tokens.clone()).parse();
        let parsed = match parsed {
            Ok(ast)
                if ast.len() == 1
                    && matches!(
                        ast.first(),
                        Some(hryuk::parser::Stmt {
                            kind: hryuk::parser::StmtKind::Expression(_),
                            ..
                        })
                    ) =>
            {
                match Lexer::tokenize(&format!("КРИК {input}")) {
                    Ok(print_tokens) => Parser::new(print_tokens).parse().or(Ok(ast)),
                    Err(_) => Ok(ast),
                }
            }
            other => other,
        };
        match parsed {
            Ok(ast) => match interpreter.interpret(&ast) {
                Ok(lines) => {
                    for line in lines {
                        println!("{line}")
                    }
                }
                Err(e) => eprintln!("Runtime error: {e}"),
            },
            Err(e) => eprintln!("Parser error: {e}"),
        }
    }
    ExitCode::SUCCESS
}
