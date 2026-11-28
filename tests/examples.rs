use std::{fs, path::PathBuf, process::Command};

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
