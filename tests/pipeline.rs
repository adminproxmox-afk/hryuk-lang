use hryuk::{Interpreter, Lexer, Parser};

fn run(source: &str) -> Result<Vec<String>, String> {
    let tokens = Lexer::tokenize(source).map_err(|e| e.to_string())?;
    let ast = Parser::new(tokens).parse().map_err(|e| e.to_string())?;
    Interpreter::new()
        .interpret(&ast)
        .map_err(|e| e.to_string())
}

#[test]
fn recursion_and_short_circuiting_work() {
    let out = run("ФУНКЦИЯ fact(n)\nЕСЛИ n <= 1 ТОГДА\nВЕРНИ 1\nКОНЕЦ\nВЕРНИ n * fact(n - 1)\nКОНЕЦ\nКРИК fact(5)\nКРИК ЛОЖЬ И 1 / 0 > 0").unwrap();
    assert_eq!(out, ["120", "ЛОЖЬ"]);
}

#[test]
fn runtime_errors_are_catchable() {
    let out = run("ПОПЫТКА\nКРИК 1 / 0\nСПАСАЙСЯ причина\nКРИК причина\nКОНЕЦ").unwrap();
    assert_eq!(out, ["Деление на ноль"]);
}

#[test]
fn runtime_errors_report_the_expression_location() {
    let error = run("\n\nКРИК 1 / 0").unwrap_err();
    assert!(error.contains("3:6"), "unexpected error: {error}");
}

#[test]
fn repl_interpreter_keeps_globals_between_runs() {
    let tokens = Lexer::tokenize("ЧЕЛ х = 40").unwrap();
    let first = Parser::new(tokens).parse().unwrap();
    let tokens = Lexer::tokenize("КРИК х + 2").unwrap();
    let second = Parser::new(tokens).parse().unwrap();
    let mut interpreter = Interpreter::new();
    interpreter.interpret(&first).unwrap();
    assert_eq!(interpreter.interpret(&second).unwrap(), ["42"]);
}
