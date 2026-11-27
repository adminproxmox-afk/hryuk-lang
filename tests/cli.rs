use std::{
    fs,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new() -> Self {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("hryuk-cli-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hryuk"))
}

#[test]
fn cli_checks_compiles_runs_and_disassembles_bytecode() {
    let temp = TempDir::new();
    let source_path = temp.0.join("пример.hryk");
    let bytecode_path = temp.0.join("пример.hbc");
    fs::write(&source_path, "ЧЕЛ x = 20 + 22\nКРИК x\n").unwrap();

    let checked = cli().arg("check").arg(&source_path).output().unwrap();
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    assert!(String::from_utf8_lossy(&checked.stdout).contains("Проверка пройдена"));

    let compiled = cli()
        .arg("compile")
        .arg(&source_path)
        .arg("-o")
        .arg(&bytecode_path)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );

    let run = cli().arg("run").arg(&bytecode_path).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "42");

    let disassembled = cli().arg("disasm").arg(&bytecode_path).output().unwrap();
    assert!(disassembled.status.success());
    let listing = String::from_utf8_lossy(&disassembled.stdout);
    assert!(
        listing.contains("["),
        "missing source byte ranges: {listing}"
    );
}

#[test]
fn cli_underlines_compile_errors() {
    let temp = TempDir::new();
    let source_path = temp.0.join("ошибка.hryk");
    fs::write(&source_path, "КРИК неизвестное\n").unwrap();

    let output = cli().arg("check").arg(&source_path).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("не объявлена"), "{stderr}");
    assert!(
        stderr.contains("КРИК неизвестное\n     ^^^^^^^^^^^"),
        "{stderr}"
    );
}

#[test]
fn direct_source_run_and_compile_resolve_relative_imports() {
    let temp = TempDir::new();
    fs::write(
        temp.0.join("main.hryk"),
        "ИМПОРТ \"lib.hryk\"\nКРИК ответ()\n",
    )
    .unwrap();
    fs::write(
        temp.0.join("lib.hryk"),
        "ФУНКЦИЯ ответ()\nВЕРНИ 42\nКОНЕЦ\n",
    )
    .unwrap();

    let run = cli()
        .arg("run")
        .arg(temp.0.join("main.hryk"))
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "42");

    let artifact = temp.0.join("program.hbc");
    let compile = cli()
        .arg("compile")
        .arg(temp.0.join("main.hryk"))
        .arg("-o")
        .arg(&artifact)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run_bytecode = cli().arg("run").arg(&artifact).output().unwrap();
    assert!(run_bytecode.status.success());
    assert_eq!(String::from_utf8_lossy(&run_bytecode.stdout).trim(), "42");

    fs::write(
        temp.0.join("lib.hryk"),
        "ФУНКЦИЯ ответ()\nКРИК 1 / 0\nВЕРНИ 0\nКОНЕЦ\n",
    )
    .unwrap();
    let failure = cli()
        .arg("run")
        .arg(temp.0.join("main.hryk"))
        .output()
        .unwrap();
    assert!(!failure.status.success());
    let stderr = String::from_utf8_lossy(&failure.stderr);
    assert!(
        stderr.contains("Runtime error in") && stderr.contains("lib.hryk"),
        "{stderr}"
    );
    assert!(stderr.contains("Деление на ноль"), "{stderr}");

    let compile_module = cli()
        .arg("compile")
        .arg(temp.0.join("main.hryk"))
        .arg("-o")
        .arg(&artifact)
        .output()
        .unwrap();
    assert!(
        compile_module.status.success(),
        "{}",
        String::from_utf8_lossy(&compile_module.stderr)
    );
    let vm_failure = cli().arg("run").arg(&artifact).output().unwrap();
    assert!(!vm_failure.status.success());
    let stderr = String::from_utf8_lossy(&vm_failure.stderr);
    assert!(
        stderr.contains("VM error in") && stderr.contains("lib.hryk"),
        "{stderr}"
    );
    assert!(stderr.contains("Деление на ноль at 2:6"), "{stderr}");

    let module_source = "ФУНКЦИЯ ответ()\nКРИК неизвестное\nКОНЕЦ\n";
    fs::write(temp.0.join("lib.hryk"), module_source).unwrap();
    let check_failure = cli()
        .arg("check")
        .arg(temp.0.join("main.hryk"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&check_failure.stderr);
    assert!(
        stderr.contains("Compile error in") && stderr.contains("lib.hryk"),
        "{stderr}"
    );
    assert!(
        stderr.contains("КРИК неизвестное\n     ^^^^^^^^^^^"),
        "{stderr}"
    );
}

#[test]
fn cli_accepts_hry_source_alias_and_imports() {
    let temp = TempDir::new();
    fs::write(
        temp.0.join("main.hry"),
        "ИМПОРТ \"lib.hry\"\nКРИК ответ()\n",
    )
    .unwrap();
    fs::write(temp.0.join("lib.hry"), "ФУНКЦИЯ ответ()\nВЕРНИ 42\nКОНЕЦ\n").unwrap();

    for command in ["check", "run", "compile"] {
        let result = cli()
            .arg(command)
            .arg(temp.0.join("main.hry"))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let artifact = temp.0.join("main.hbc");
    let run = cli().arg("run").arg(&artifact).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "42");
}
