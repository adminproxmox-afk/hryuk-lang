use hryuk::{Bytecode, Compiler, Interpreter, Lexer, Parser, Vm, disassemble};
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
        Some("lsp") => match hryuk::language_service::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("LSP error: {error}");
                ExitCode::FAILURE
            }
        },
        Some("init") => {
            let root = args
                .get(1)
                .map_or_else(|| std::path::PathBuf::from("."), std::path::PathBuf::from);
            match hryuk::project::init(&root) {
                Ok(()) => {
                    println!("Создан проект: {}", root.display());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Ошибка проекта: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("build") => {
            let root = args
                .get(1)
                .map_or_else(|| std::path::PathBuf::from("."), std::path::PathBuf::from);
            match hryuk::project::build(&root) {
                Ok(path) => {
                    println!("Собран байткод: {}", path.display());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Ошибка сборки проекта: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(command @ ("run" | "tokens" | "ast" | "compile" | "check" | "disasm")) => {
            let path = args.get(1).filter(|p| p.as_str() != "--no-animation");
            let Some(path) = path else {
                eprintln!("Команда {command} требует путь к .hryk файлу");
                return ExitCode::from(2);
            };
            if command == "run" && std::path::Path::new(path).is_dir() {
                let artifact = match hryuk::project::build(std::path::Path::new(path)) {
                    Ok(path) => path,
                    Err(e) => {
                        eprintln!("Ошибка сборки проекта: {e}");
                        return ExitCode::FAILURE;
                    }
                };
                let bytes = match fs::read(&artifact) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        eprintln!("Не удалось прочитать {}: {e}", artifact.display());
                        return ExitCode::FAILURE;
                    }
                };
                let bytecode = match Bytecode::from_bytes(&bytes) {
                    Ok(code) => code,
                    Err(e) => {
                        eprintln!("Ошибка байткода: {e}");
                        return ExitCode::FAILURE;
                    }
                };
                return match Vm::new(bytecode).run() {
                    Ok(lines) => {
                        for line in lines {
                            println!("{line}");
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        print_vm_diagnostic(&e.to_string(), e.source.as_deref());
                        ExitCode::FAILURE
                    }
                };
            }
            if command == "disasm" || (command == "run" && path.ends_with(".hbc")) {
                let bytes = match fs::read(path) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        eprintln!("Не удалось прочитать {path}: {e}");
                        return ExitCode::FAILURE;
                    }
                };
                let bytecode = match Bytecode::from_bytes(&bytes) {
                    Ok(code) => code,
                    Err(e) => {
                        eprintln!("Ошибка байткода: {e}");
                        return ExitCode::FAILURE;
                    }
                };
                if command == "disasm" {
                    print!("{}", disassemble(&bytecode));
                    return ExitCode::SUCCESS;
                }
                return match Vm::new(bytecode).run() {
                    Ok(lines) => {
                        for line in lines {
                            println!("{line}");
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        print_vm_diagnostic(&e.to_string(), e.source.as_deref());
                        ExitCode::FAILURE
                    }
                };
            }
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
                    print_source_diagnostic(
                        "Ошибка лексера",
                        &e.to_string(),
                        &source,
                        e.line,
                        e.column,
                    );
                    return ExitCode::FAILURE;
                }
            };
            let has_imports = tokens
                .iter()
                .any(|token| token.kind == hryuk::TokenKind::Import);
            let program = if command == "tokens" {
                None
            } else {
                Some(hryuk::project::load_source(std::path::Path::new(path)))
            };
            match command {
                "tokens" => {
                    for t in tokens {
                        println!("{}:{}\t{:?}", t.line, t.column, t.kind);
                    }
                    ExitCode::SUCCESS
                }
                "ast" => match program.expect("AST command loads a program") {
                    Ok(ast) => {
                        println!("{ast:#?}");
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("Ошибка исходного кода: {e}");
                        ExitCode::FAILURE
                    }
                },
                "check" | "compile" => match program.expect("check and compile load a program") {
                    Ok(ast) => match Compiler::compile(&ast) {
                        Ok(_bytecode) if command == "check" => {
                            println!("Проверка пройдена");
                            ExitCode::SUCCESS
                        }
                        Ok(bytecode) => {
                            let output = args
                                .windows(2)
                                .find(|pair| pair[0] == "-o")
                                .map(|pair| pair[1].as_str())
                                .map(str::to_owned)
                                .unwrap_or_else(|| {
                                    std::path::Path::new(path)
                                        .with_extension("hbc")
                                        .to_string_lossy()
                                        .into_owned()
                                });
                            match bytecode.to_bytes().and_then(|bytes| {
                                fs::write(&output, bytes).map_err(|e| e.to_string())
                            }) {
                                Ok(()) => {
                                    println!("Скомпилировано: {output}");
                                    ExitCode::SUCCESS
                                }
                                Err(e) => {
                                    eprintln!("Не удалось записать {output}: {e}");
                                    ExitCode::FAILURE
                                }
                            }
                        }
                        Err(e) => {
                            let module_source = e
                                .source
                                .as_ref()
                                .and_then(|path| fs::read_to_string(path).ok());
                            let label = e.source.as_ref().map_or_else(
                                || "Ошибка компиляции (Compile error)".to_owned(),
                                |path| {
                                    format!(
                                        "Ошибка компиляции (Compile error in {})",
                                        path.display()
                                    )
                                },
                            );
                            print_source_diagnostic_range(
                                &label,
                                &e.to_string(),
                                module_source.as_deref().unwrap_or(&source),
                                e.line,
                                e.column,
                                e.length,
                            );
                            ExitCode::FAILURE
                        }
                    },
                    Err(e) => {
                        eprintln!("Ошибка исходного кода: {e}");
                        ExitCode::FAILURE
                    }
                },
                _ => match program.expect("run command loads a program") {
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
                                let diagnostic_source = e
                                    .source
                                    .as_ref()
                                    .and_then(|path| fs::read_to_string(path).ok());
                                if let Some(module_source) = diagnostic_source {
                                    let label = e.source.as_ref().map_or_else(
                                        || "Runtime error".to_owned(),
                                        |path| format!("Runtime error in {}", path.display()),
                                    );
                                    print_source_diagnostic(
                                        &label,
                                        &e.to_string(),
                                        &module_source,
                                        e.line,
                                        e.column,
                                    );
                                } else if has_imports {
                                    eprintln!("Runtime error: {e}");
                                } else {
                                    print_source_diagnostic(
                                        "Runtime error",
                                        &e.to_string(),
                                        &source,
                                        e.line,
                                        e.column,
                                    );
                                }
                                ExitCode::FAILURE
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!("Ошибка исходного кода: {e}");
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

fn print_source_diagnostic(label: &str, message: &str, source: &str, line: usize, column: usize) {
    print_source_diagnostic_range(label, message, source, line, column, 1);
}

fn print_vm_diagnostic(message: &str, source: Option<&std::path::Path>) {
    if let Some(source) = source {
        eprintln!("Ошибка VM (VM error in {}): {message}", source.display());
    } else {
        eprintln!("Ошибка VM (VM error): {message}");
    }
}

fn print_source_diagnostic_range(
    label: &str,
    message: &str,
    source: &str,
    line: usize,
    column: usize,
    width: usize,
) {
    eprintln!("{label}: {message}");
    if let Some(line_text) = source.lines().nth(line.saturating_sub(1)) {
        eprintln!("{line_text}");
        let prefix: String = line_text
            .chars()
            .take(column.saturating_sub(1))
            .map(|character| if character == '\t' { '\t' } else { ' ' })
            .collect();
        eprintln!("{prefix}{}", "^".repeat(width.max(1)));
    }
}

fn print_help() {
    println!(
        "HRYUK — язык программирования\n\nИспользование:\n  hryuk init [каталог]         Создать проект\n  hryuk build [каталог]        Собрать проект в target/<имя>.hbc\n  hryuk run <файл.hryk|файл.hbc> Выполнить исходник или байткод\n  hryuk compile <файл.hryk> [-o файл.hbc]\n  hryuk check <файл.hryk>      Проверить поддерживаемость и синтаксис\n  hryuk disasm <файл.hbc>      Показать инструкции\n  hryuk tokens <файл.hryk>     Показать токены\n  hryuk ast <файл.hryk>        Вывести AST\n  hryuk repl                   Открыть REPL\n  hryuk lsp                    Запустить Language Server для редактора\n  hryuk version                Показать версию\n  hryuk help                   Показать справку"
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
                eprintln!("Ошибка лексера: {e}");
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
