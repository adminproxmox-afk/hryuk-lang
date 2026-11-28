use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

#[test]
fn every_shipped_source_example_checks_and_runs() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cli = env!("CARGO_BIN_EXE_hryuk");
    let examples = root.join("examples");
    let mut sources: Vec<_> = fs::read_dir(&examples)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "hryk")
        })
        .collect();
    sources.sort();
    assert!(
        !sources.is_empty(),
        "the repository should ship source examples"
    );

    for source in sources {
        let check = Command::new(cli)
            .arg("check")
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            check.status.success(),
            "example {} failed `hryuk check`: {}",
            source.display(),
            String::from_utf8_lossy(&check.stderr)
        );
        let run = Command::new(cli).arg("run").arg(&source).output().unwrap();
        assert!(
            run.status.success(),
            "example {} failed `hryuk run`: {}",
            source.display(),
            String::from_utf8_lossy(&run.stderr)
        );
    }

    let bytecode = Command::new(cli)
        .arg("run")
        .arg(examples.join("loops.hbc"))
        .output()
        .unwrap();
    assert!(
        bytecode.status.success(),
        "shipped bytecode example failed: {}",
        String::from_utf8_lossy(&bytecode.stderr)
    );
}

#[test]
fn task_manager_supports_crud_search_and_persistence() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cli = env!("CARGO_BIN_EXE_hryuk");
    let working = std::env::temp_dir().join(format!(
        "hryuk-task-manager-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&working).unwrap();
    let program = root.join("examples/task_manager.hryk");

    let mut child = Command::new(cli)
        .arg("run")
        .arg(&program)
        .current_dir(&working)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all("2\nПозвонить маме\n2\nКупить хлеб\n3\n1\n5\nхлеб\n4\n2\n1\n0\n".as_bytes())
        .unwrap();
    let first = child.wait_with_output().unwrap();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let transcript = String::from_utf8_lossy(&first.stdout);
    assert!(transcript.contains("Найдено: 1"), "{transcript}");
    assert!(
        transcript.contains("Удалена задача: [ ] Купить хлеб"),
        "{transcript}"
    );
    assert!(
        transcript.find("║ 0. Сохранить и выйти").unwrap()
            < transcript.find("Выберите действие:").unwrap(),
        "menu should be printed before the input prompt: {transcript}"
    );
    assert_eq!(
        fs::read_to_string(working.join("hryuk_tasks.txt"))
            .unwrap()
            .trim(),
        "[x] Позвонить маме"
    );

    let mut child = Command::new(cli)
        .arg("run")
        .arg(&program)
        .current_dir(&working)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"1\n0\n").unwrap();
    let second = child.wait_with_output().unwrap();
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(
        String::from_utf8_lossy(&second.stdout).contains("[x] Позвонить маме"),
        "{}",
        String::from_utf8_lossy(&second.stdout)
    );
    fs::remove_dir_all(working).unwrap();
}
