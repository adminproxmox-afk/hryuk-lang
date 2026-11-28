use hryuk::{Bytecode, Compiler, Interpreter, Lexer, Parser, Vm};

fn compare(source: &str) -> Vec<String> {
    let ast = Parser::new(Lexer::tokenize(source).unwrap())
        .parse()
        .unwrap();
    let expected = Interpreter::new().interpret(&ast).unwrap();
    let bytecode = Compiler::compile(&ast).unwrap();
    let bytes = bytecode.to_bytes().unwrap();
    let loaded = Bytecode::from_bytes(&bytes).unwrap();
    let actual = Vm::new(loaded).run().unwrap();
    assert_eq!(actual, expected, "source: {source}");
    actual
}

fn compare_error(source: &str) -> String {
    let ast = Parser::new(Lexer::tokenize(source).unwrap())
        .parse()
        .unwrap();
    let interpreted = Interpreter::new().interpret(&ast).unwrap_err();
    let bytecode = Compiler::compile(&ast).unwrap();
    let actual = Vm::new(bytecode).run().unwrap_err();
    assert_eq!(actual.message, interpreted.message, "source: {source}");
    assert_eq!(actual.line, interpreted.line, "source: {source}");
    assert_eq!(actual.column, interpreted.column, "source: {source}");
    assert_eq!(actual.start, interpreted.start, "source: {source}");
    assert_eq!(actual.end, interpreted.end, "source: {source}");
    actual.message
}

#[test]
fn arithmetic_conditions_and_short_circuit_match_interpreter() {
    assert_eq!(
        compare("КРИК 10 + 20 * 3\nКРИК 100 / 5\nКРИК ЛОЖЬ И 1 / 0 > 0\nКРИК ИСТИНА ИЛИ ЛОЖЬ"),
        ["70", "20", "ЛОЖЬ", "ИСТИНА"]
    );
}

#[test]
fn loops_break_and_continue_match_interpreter() {
    let source = "ЧЕЛ i = 0\nПОКА i < 5\ni = i + 1\nЕСЛИ i == 2 ТОГДА\nПРОДОЛЖАЙ\nКОНЕЦ\nЕСЛИ i == 4 ТОГДА\nПРЕРВИ\nКОНЕЦ\nКРИК i\nКОНЕЦ\nКРИК i";
    assert_eq!(compare(source), ["1", "3", "4"]);
}

#[test]
fn indexed_array_assignment_matches_interpreter_and_vm() {
    let source = "ЧЕЛ значения = [10, 20]\nзначения[1] = 42\nКРИК значения[1]";
    assert_eq!(compare(source), ["42"]);
}

#[test]
fn counted_for_loop_and_loop_control_match_interpreter() {
    let source = "ЧЕЛ сумма = 0\nДЛЯ i ОТ 0 ДО 8\nЕСЛИ i == 2 ТОГДА\nПРОДОЛЖАЙ\nКОНЕЦ\nЕСЛИ i == 6 ТОГДА\nПРЕРВИ\nКОНЕЦ\nсумма = сумма + i\nКОНЕЦ\nКРИК сумма";
    assert_eq!(compare(source), ["13"]);
}

#[test]
fn counted_for_loop_evaluates_bound_once_and_uses_exclusive_end() {
    let source = "ЧЕЛ calls = 0\nФУНКЦИЯ предел()\ncalls = calls + 1\nВЕРНИ 3\nКОНЕЦ\nДЛЯ i ОТ 1 ДО предел()\nКРИК i\nКОНЕЦ\nКРИК calls";
    assert_eq!(compare(source), ["1", "2", "1"]);
}

#[test]
fn foreach_array_loop_matches_interpreter_and_loop_control() {
    let source = "ЧЕЛ значения = [10, 20, 30, 40]\nЧЕЛ сумма = 0\nДЛЯ КАЖДОГО значение В значения\nЕСЛИ значение == 20 ТОГДА\nПРОДОЛЖАЙ\nКОНЕЦ\nЕСЛИ значение == 40 ТОГДА\nПРЕРВИ\nКОНЕЦ\nсумма = сумма + значение\nКОНЕЦ\nКРИК сумма";
    assert_eq!(compare(source), ["40"]);
}

#[test]
fn foreach_evaluates_array_once_and_keeps_initial_length() {
    let source = "ЧЕЛ вызовы = 0\nЧЕЛ значения = [1, 2]\nФУНКЦИЯ получить()\nвызовы = вызовы + 1\nВЕРНИ значения\nКОНЕЦ\nДЛЯ КАЖДОГО значение В получить()\nКРИК значение\nДобавить(значения, 99)\nКОНЕЦ\nКРИК вызовы\nКРИК Длина(значения)";
    assert_eq!(compare(source), ["1", "2", "1", "4"]);
}

#[test]
fn foreach_observes_replaced_array_elements() {
    let source = "ЧЕЛ значения = [1, 2]\nДЛЯ КАЖДОГО значение В значения\nЕСЛИ значение == 1 ТОГДА\nзначения[1] = 7\nКОНЕЦ\nКРИК значение\nКОНЕЦ";
    assert_eq!(compare(source), ["1", "7"]);
}

#[test]
fn string_standard_library_matches_interpreter_and_vm() {
    let source = "ЧЕЛ части = Разделить(\"ХРЮК язык\", \" \")\nКРИК Объединить(части, \"-\")\nКРИК Заменить(\"Хрюк\", \"юк\", \"УР\")\nКРИК Найти(\"абвгд\", \"г\")\nКРИК Содержит(\"компилятор\", \"пил\")\nКРИК НачинаетсяС(\"ХРЮК\", \"ХР\")\nКРИК ЗаканчиваетсяНа(\"ХРЮК\", \"ЮК\")\nКРИК ВерхнийРегистр(\"хрюк\")\nКРИК НижнийРегистр(\"ЯЗЫК\")\nКРИК Обрезать(\"  слово  \")";
    assert_eq!(
        compare(source),
        [
            "ХРЮК-язык",
            "ХрУР",
            "3",
            "ИСТИНА",
            "ИСТИНА",
            "ИСТИНА",
            "ХРЮК",
            "язык",
            "слово"
        ]
    );
}

#[test]
fn empty_arrays_unicode_strings_and_rounding_match_interpreter_and_vm() {
    assert_eq!(
        compare(
            "ЧЕЛ пустой = []\nКРИК Длина(пустой)\nКРИК Тип(пустой)\nКРИК УдалитьПоследний(пустой)\nКРИК Длина(\"ёж🙂\")\nКРИК Найти(\"ёж🙂\", \"🙂\")\nКРИК \"ёж🙂\"[1]\nКРИК Округлить(2.5)\nКРИК Округлить(-2.5)\nКРИК Пол(-2.2)\nКРИК Потолок(-2.2)"
        ),
        ["0", "массив", "ПУСТО", "3", "2", "ж", "3", "-3", "-3", "-2"]
    );
    assert_eq!(
        compare("ДЛЯ КАЖДОГО x В []\nКРИК x\nКОНЕЦ\nКРИК \"готово\""),
        ["готово"]
    );
}

#[test]
fn indexed_array_insert_and_remove_match_interpreter_and_vm() {
    assert_eq!(
        compare(
            "ЧЕЛ числа = []\nВставить(числа, 0, 2)\nВставить(числа, 0, 1)\nВставить(числа, Длина(числа), 3)\nКРИК числа\nКРИК Удалить(числа, 1)\nКРИК числа\nКРИК Удалить(числа, 0)\nКРИК Удалить(числа, 0)\nКРИК Длина(числа)"
        ),
        ["[1, 2, 3]", "2", "[1, 3]", "1", "3", "0"]
    );
}

#[test]
fn additional_math_and_unicode_substring_functions_match_interpreter_and_vm() {
    assert_eq!(
        compare(
            "КРИК Корень(9)\nКРИК Степень(2, 3)\nКРИК Подстрока(\"ёж🙂\", 1, 2)\nКРИК Подстрока(\"ёж🙂\", 3, 0)"
        ),
        ["3", "8", "ж🙂", ""]
    );
    assert!(compare_error("КРИК Корень(-1)").contains("неотрицательное число"));
    assert!(compare_error("КРИК Подстрока(\"abc\", 2, 2)").contains("вне границ"));
    assert!(compare_error("КРИК Подстрока(\"abc\", -1, 1)").contains("Индекс должен"));
}

#[test]
fn random_requires_finite_ordered_bounds_and_stays_in_range() {
    for source in [
        "КРИК Случайное(Число(\"NaN\"), 1)",
        "КРИК Случайное(Число(\"inf\"), 1)",
        "КРИК Случайное(2, 1)",
    ] {
        assert!(!compare_error(source).is_empty(), "source: {source}");
    }

    let source = "КРИК Случайное(-Число(\"1e308\"), Число(\"1e308\"))";
    let ast = Parser::new(Lexer::tokenize(source).unwrap())
        .parse()
        .unwrap();
    let interpreted = Interpreter::new().interpret(&ast).unwrap()[0]
        .parse::<f64>()
        .unwrap();
    let vm = Vm::new(Compiler::compile(&ast).unwrap()).run().unwrap()[0]
        .parse::<f64>()
        .unwrap();
    assert!((-1e308..=1e308).contains(&interpreted));
    assert!((-1e308..=1e308).contains(&vm));
}

#[test]
fn builtins_registered_in_both_engines_match_the_shared_catalog() {
    let source = hryuk::stdlib::BUILTIN_NAMES
        .iter()
        .map(|name| format!("КРИК {name}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        compare(&source),
        vec!["<стандартная функция>"; hryuk::stdlib::BUILTIN_NAMES.len()]
    );
}

#[test]
fn string_conversion_and_printing_handle_recursive_arrays() {
    assert_eq!(
        compare("ЧЕЛ цикл = []\nДобавить(цикл, цикл)\nКРИК цикл\nКРИК Строка(цикл)"),
        ["[<цикл>]", "[<цикл>]"]
    );
}

#[test]
fn runtime_type_and_index_errors_match_interpreter_and_vm() {
    for source in [
        "КРИК Длина(42)",
        "Добавить(42, 1)",
        "УдалитьПоследний(ИСТИНА)",
        "Число(ИСТИНА)",
        "КРИК Минимум(1, \"два\")",
        "ЧЕЛ пустой = []\nКРИК пустой[0]",
        "ЧЕЛ один = [7]\nКРИК один[-1]",
        "КРИК \"я\"[1]",
        "КРИК 1 + ИСТИНА",
        "КРИК 1 - ИСТИНА",
        "КРИК ИСТИНА < 2",
        "ЧЕЛ пустой = []\nВставить(пустой, 1, 7)",
        "ЧЕЛ пустой = []\nКРИК Удалить(пустой, 0)",
        "ЧЕЛ один = [7]\nВставить(один, 2, 8)",
    ] {
        assert!(!compare_error(source).is_empty(), "source: {source}");
    }
}

#[test]
fn nested_function_errors_keep_the_original_location_in_both_engines() {
    let source =
        "ФУНКЦИЯ глубже()\nКРИК Длина(42)\nКОНЕЦ\nФУНКЦИЯ вызвать()\nглубже()\nКОНЕЦ\nвызвать()";
    assert!(compare_error(source).contains("Длина ждёт строку или массив"));

    let caught = "ФУНКЦИЯ упасть()\nКРИК Длина(42)\nКОНЕЦ\nПОПЫТКА\nупасть()\nСПАСАЙСЯ ошибка\nКРИК ошибка\nКОНЕЦ\nКРИК \"после\"";
    assert_eq!(
        compare(caught),
        ["Длина ждёт строку или массив, получено число", "после"]
    );
}

#[test]
fn file_standard_library_matches_interpreter_and_vm() {
    let path = std::env::temp_dir().join(format!(
        "hryuk-stdlib-{}-{}.txt",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = path
        .to_string_lossy()
        .replace('\\', "/")
        .replace('"', "\\\"");
    let source = format!(
        "ФайлЗаписать(\"{path}\", \"HR\")\nФайлДобавить(\"{path}\", \"YUK\")\nКРИК ФайлСуществует(\"{path}\")\nКРИК ФайлЧитать(\"{path}\")\nФайлУдалить(\"{path}\")\nКРИК ФайлСуществует(\"{path}\")"
    );
    assert_eq!(compare(&source), ["ИСТИНА", "HRYUK", "ЛОЖЬ"]);
}

#[test]
fn vm_console_prompts_for_input_and_streams_output() {
    use std::{
        sync::{Arc, atomic::AtomicBool, mpsc},
        thread,
        time::Duration,
    };

    let ast = Parser::new(Lexer::tokenize("КРИК Ввод(\"Имя?\")").unwrap())
        .parse()
        .unwrap();
    let bytecode = Compiler::compile(&ast).unwrap();
    let (prompt_tx, prompt_rx) = mpsc::channel();
    let (answer_tx, answer_rx) = mpsc::channel();
    let (output_tx, output_rx) = mpsc::channel();
    let vm_thread = thread::spawn(move || {
        Vm::new(bytecode).run_with_console(
            prompt_tx,
            answer_rx,
            output_tx,
            Arc::new(AtomicBool::new(false)),
        )
    });

    assert_eq!(
        prompt_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        "Имя?"
    );
    answer_tx.send("Вася  ".into()).unwrap();
    assert_eq!(
        output_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        "Вася"
    );
    assert_eq!(vm_thread.join().unwrap().unwrap(), ["Вася"]);
}

#[test]
fn vm_console_can_cancel_a_running_loop() {
    use std::sync::{Arc, atomic::AtomicBool, mpsc};

    let ast = Parser::new(Lexer::tokenize("ПОКА ИСТИНА\nКОНЕЦ").unwrap())
        .parse()
        .unwrap();
    let bytecode = Compiler::compile(&ast).unwrap();
    let (prompt_tx, _prompt_rx) = mpsc::channel();
    let (_answer_tx, answer_rx) = mpsc::channel();
    let (output_tx, _output_rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(true));
    let error = Vm::new(bytecode)
        .run_with_console(prompt_tx, answer_rx, output_tx, cancel)
        .unwrap_err();
    assert_eq!(error.message, "Выполнение остановлено пользователем");
}

#[test]
fn recursion_arrays_and_returned_closures_match_interpreter() {
    let source = "ФУНКЦИЯ факториал(n)\nЕСЛИ n <= 1 ТОГДА\nВЕРНИ 1\nКОНЕЦ\nВЕРНИ n * факториал(n - 1)\nКОНЕЦ\nФУНКЦИЯ создать()\nЧЕЛ число = 0\nФУНКЦИЯ следующий()\nчисло = число + 1\nВЕРНИ число\nКОНЕЦ\nВЕРНИ следующий\nКОНЕЦ\nЧЕЛ счётчик = создать()\nЧЕЛ массив = [факториал(5)]\nДобавить(массив, счётчик())\nДобавить(массив, счётчик())\nКРИК массив[0]\nКРИК массив[1]\nКРИК массив[2]";
    assert_eq!(compare(source), ["120", "1", "2"]);
}

#[test]
fn malformed_bytecode_is_rejected_without_panicking() {
    assert!(Bytecode::from_bytes(b"bad").is_err());
    let ast = Parser::new(Lexer::tokenize("КРИК 1").unwrap())
        .parse()
        .unwrap();
    let mut bytes = Compiler::compile(&ast).unwrap().to_bytes().unwrap();
    assert!(Bytecode::from_bytes(&bytes[..bytes.len() - 1]).is_err());
    bytes[4] = 99;
    assert!(Bytecode::from_bytes(&bytes).is_err());
    let mut bytes = Compiler::compile(&ast).unwrap().to_bytes().unwrap();
    let first_instruction = 16 + 4 + 4 + 9 + 4 + 11 + 4 + 4;
    bytes[first_instruction] = 255;
    assert!(Bytecode::from_bytes(&bytes).is_err());

    let ast = Parser::new(Lexer::tokenize("ПОКА ЛОЖЬ\nКОНЕЦ").unwrap())
        .parse()
        .unwrap();
    let mut bytes = Compiler::compile(&ast).unwrap().to_bytes().unwrap();
    let jump = bytes.iter().position(|byte| *byte == 23).unwrap();
    bytes[jump + 1..jump + 5].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Bytecode::from_bytes(&bytes).is_err());
}

#[test]
fn bytecode_verifier_rejects_stack_underflow_and_inconsistent_joins() {
    use hryuk::compiler::{Constant, FunctionCode, LocatedOp, Op};
    let op = |op| LocatedOp {
        op,
        line: 1,
        column: 1,
        start: 0,
        end: 0,
        source: None,
    };
    let make = |constants, code| Bytecode {
        functions: vec![FunctionCode {
            name: "main".into(),
            params: vec![],
            code,
        }],
        constants,
        main: 0,
    };
    let underflow = make(vec![], vec![op(Op::Pop), op(Op::Halt)]);
    assert!(
        Bytecode::from_bytes(&underflow.to_bytes().unwrap())
            .unwrap_err()
            .contains("стеке")
    );

    let unbalanced = make(
        vec![Constant::Boolean(true), Constant::Number(1.0)],
        vec![
            op(Op::Constant(0)),
            op(Op::JumpIfFalse(4)),
            op(Op::Constant(1)),
            op(Op::Jump(5)),
            op(Op::Jump(5)),
            op(Op::Print),
            op(Op::Halt),
        ],
    );
    assert!(
        Bytecode::from_bytes(&unbalanced.to_bytes().unwrap())
            .unwrap_err()
            .contains("Несогласованный стек")
    );

    let unclosed_scope = make(vec![], vec![op(Op::EnterScope), op(Op::Halt)]);
    assert!(
        Bytecode::from_bytes(&unclosed_scope.to_bytes().unwrap())
            .unwrap_err()
            .contains("HALT оставляет открытую область")
    );

    let dead_underflow = make(vec![], vec![op(Op::Halt), op(Op::Pop), op(Op::Halt)]);
    assert!(
        Bytecode::from_bytes(&dead_underflow.to_bytes().unwrap())
            .unwrap_err()
            .contains("Недостаточно значений")
    );
}

#[test]
fn lexer_ast_and_bytecode_retain_utf8_source_ranges() {
    let source = "КРИК 1 + 2";
    let tokens = Lexer::tokenize(source).unwrap();
    let number = tokens
        .iter()
        .find(|t| matches!(t.kind, hryuk::TokenKind::Number(_)))
        .unwrap();
    assert_eq!(&source[number.span.start..number.span.end], "1");
    let ast = Parser::new(tokens).parse().unwrap();
    assert_eq!((ast[0].span.start, ast[0].span.end), (0, source.len()));
    let expression = match &ast[0].kind {
        hryuk::parser::StmtKind::Print(hryuk::parser::Expr::Located { span, .. }) => *span,
        _ => panic!("expected expression span"),
    };
    let bytecode = Compiler::compile(&ast).unwrap();
    let add = bytecode.functions[0]
        .code
        .iter()
        .find(|x| matches!(x.op, hryuk::compiler::Op::Add))
        .unwrap();
    assert_eq!((add.start, add.end), (expression.start, expression.end));
    assert_eq!(&source[add.start..add.end], "1 + 2");
}

#[test]
fn runtime_failures_keep_matching_messages_and_locations() {
    for source in ["КРИК 1 / 0", "ФУНКЦИЯ f(x)\nВЕРНИ x\nКОНЕЦ\nКРИК f()"]
    {
        let ast = Parser::new(Lexer::tokenize(source).unwrap())
            .parse()
            .unwrap();
        let interpreted_error = Interpreter::new().interpret(&ast).unwrap_err();
        let interpreted = interpreted_error.to_string();
        let bytecode = Compiler::compile(&ast).unwrap();
        let vm_error = Vm::new(bytecode).run().unwrap_err();
        let vm = vm_error.to_string();
        assert_eq!(vm, interpreted, "source: {source}");
        assert_eq!(
            (vm_error.start, vm_error.end),
            (interpreted_error.start, interpreted_error.end),
            "source range: {source}"
        );
    }
}

#[test]
fn try_catches_runtime_failures_from_nested_functions() {
    let source = "ФУНКЦИЯ упасть()\nКРИК 1 / 0\nКОНЕЦ\nПОПЫТКА\nупасть()\nСПАСАЙСЯ причина\nКРИК причина\nКОНЕЦ\nКРИК \"после\"";
    assert_eq!(compare(source), ["Деление на ноль", "после"]);
}

#[test]
fn nested_try_handlers_and_normal_completion_match_interpreter() {
    let source = "ПОПЫТКА\nПОПЫТКА\nПЕРЕПОЛОХ \"inner\"\nСПАСАЙСЯ внутренняя\nКРИК внутренняя\nКОНЕЦ\nКРИК \"outer ok\"\nСПАСАЙСЯ внешняя\nКРИК внешняя\nКОНЕЦ";
    assert_eq!(compare(source), ["inner", "outer ok"]);
}

#[test]
fn return_and_loop_exits_discard_active_handlers_and_scopes() {
    let source = "ФУНКЦИЯ выйти()\nПОПЫТКА\nВЕРНИ 7\nСПАСАЙСЯ ошибка\nВЕРНИ 0\nКОНЕЦ\nКОНЕЦ\nЧЕЛ i = 0\nПОКА i < 4\ni = i + 1\nПОПЫТКА\nЕСЛИ i == 2 ТОГДА\nПРОДОЛЖАЙ\nКОНЕЦ\nЕСЛИ i == 3 ТОГДА\nПРЕРВИ\nКОНЕЦ\nСПАСАЙСЯ ошибка\nКОНЕЦ\nКРИК i\nКОНЕЦ\nКРИК выйти()\nКРИК i";
    assert_eq!(compare(source), ["1", "7", "3"]);
}

#[test]
fn semantic_checks_report_unknown_names_and_invalid_control_flow() {
    for (source, line) in [("\nКРИК неизвестная", 2), ("ПРЕРВИ", 1), ("ВЕРНИ 1", 1)]
    {
        let ast = Parser::new(Lexer::tokenize(source).unwrap())
            .parse()
            .unwrap();
        let error = Compiler::compile(&ast).unwrap_err();
        assert_eq!(error.line, line);
    }
    assert!(
        Compiler::compile(
            &Parser::new(Lexer::tokenize("КРИК Длина(\"х\")").unwrap())
                .parse()
                .unwrap()
        )
        .is_ok()
    );
    let ast =
        Parser::new(Lexer::tokenize("ПОКА ИСТИНА\nФУНКЦИЯ f()\nПРЕРВИ\nКОНЕЦ\nКОНЕЦ").unwrap())
            .parse()
            .unwrap();
    assert!(
        Compiler::compile(&ast)
            .unwrap_err()
            .message
            .contains("только внутри цикла")
    );
}
