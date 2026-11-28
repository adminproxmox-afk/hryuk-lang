use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "hryuk-project-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn project_init_build_and_run_work_end_to_end() {
    let temp = Temp::new();
    let cli = env!("CARGO_BIN_EXE_hryuk");
    let init = Command::new(cli).arg("init").arg(&temp.0).output().unwrap();
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );
    let manifest = fs::read_to_string(temp.0.join("hryuk.toml")).unwrap();
    assert!(manifest.contains("entry = \"src/main.hryk\""));
    assert!(temp.0.join("README.md").is_file());
    assert_eq!(
        fs::read_to_string(temp.0.join(".gitignore")).unwrap(),
        "/target/\n"
    );

    let build = Command::new(cli)
        .arg("build")
        .arg(&temp.0)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let artifact = temp.0.join("target").join(format!(
        "{}.hbc",
        temp.0.file_name().unwrap().to_string_lossy()
    ));
    assert!(artifact.is_file());

    let run = Command::new(cli)
        .arg("run")
        .arg(&artifact)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "Привет из HRYUK!"
    );

    let run_project = Command::new(cli).arg("run").arg(&temp.0).output().unwrap();
    assert!(
        run_project.status.success(),
        "{}",
        String::from_utf8_lossy(&run_project.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_project.stdout).trim(),
        "Привет из HRYUK!"
    );
}

#[test]
fn init_does_not_overwrite_existing_scaffold_files() {
    let temp = Temp::new();
    let readme = temp.0.join("README.md");
    fs::write(&readme, "keep my notes\n").unwrap();
    let error = hryuk::project::init(&temp.0).unwrap_err();
    assert!(error.contains("README.md"));
    assert_eq!(fs::read_to_string(readme).unwrap(), "keep my notes\n");
    assert!(!temp.0.join("hryuk.toml").exists());
}

#[test]
fn manifest_rejects_paths_that_escape_the_project() {
    let manifest =
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nentry = \"../outside.hryk\"\n";
    assert!(hryuk::project::Manifest::parse(manifest).is_err());
}

#[test]
fn project_imports_relative_modules_once_and_reports_cycles() {
    let temp = Temp::new();
    let source = temp.0.join("src");
    fs::create_dir_all(source.join("lib")).unwrap();
    fs::write(
        temp.0.join("hryuk.toml"),
        "[package]\nname = \"imports\"\nversion = \"0.1.0\"\nentry = \"src/main.hryk\"\n",
    )
    .unwrap();
    fs::write(
        source.join("main.hryk"),
        "ИМПОРТ \"lib/math.hryk\"\nИМПОРТ \"lib/math.hryk\"\nКРИК сорок_два()\n",
    )
    .unwrap();
    fs::write(
        source.join("lib/math.hryk"),
        "ФУНКЦИЯ сорок_два()\nВЕРНИ 42\nКОНЕЦ\n",
    )
    .unwrap();
    let artifact = hryuk::project::build(&temp.0).unwrap();
    let bytes = fs::read(artifact).unwrap();
    let bytecode = hryuk::Bytecode::from_bytes(&bytes).unwrap();
    assert_eq!(hryuk::Vm::new(bytecode).run().unwrap(), ["42"]);

    fs::write(source.join("lib/math.hryk"), "ИМПОРТ \"../main.hryk\"\n").unwrap();
    let error = hryuk::project::build(&temp.0).unwrap_err();
    assert!(error.contains("цикл импорта"), "{error}");
}

#[test]
fn language_service_loader_uses_unsaved_entry_text_and_imports() {
    let temp = Temp::new();
    let entry = temp.0.join("main.hryk");
    fs::write(&entry, "КРИК \"сохранённый\"\n").unwrap();
    fs::write(
        temp.0.join("lib.hryk"),
        "ФУНКЦИЯ ответ()\nВЕРНИ \"из модуля\"\nКОНЕЦ\n",
    )
    .unwrap();
    let ast =
        hryuk::project::load_source_with_override(&entry, "ИМПОРТ \"lib.hryk\"\nКРИК ответ()\n")
            .unwrap();
    let bytecode = hryuk::Compiler::compile(&ast).unwrap();
    assert_eq!(hryuk::Vm::new(bytecode).run().unwrap(), ["из модуля"]);
}
