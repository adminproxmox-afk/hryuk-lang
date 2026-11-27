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
    assert!(stderr.contains("КРИК неизвестное\n     ^"), "{stderr}");
}
