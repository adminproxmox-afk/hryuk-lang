use crate::{Compiler, Lexer, Parser};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub entry: PathBuf,
}

impl Manifest {
    pub fn parse(input: &str) -> Result<Self, String> {
        let mut section = String::new();
        let mut values = BTreeMap::new();
        for (line_number, line) in input.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_owned();
                if section != "package" {
                    return Err(format!(
                        "Неизвестная секция манифеста в строке {}",
                        line_number + 1
                    ));
                }
                continue;
            }
            if section != "package" {
                return Err(format!(
                    "Поля манифеста должны находиться в [package], строка {}",
                    line_number + 1
                ));
            }
            let (key, raw) = line
                .split_once('=')
                .ok_or_else(|| format!("Ожидался key = value в строке {}", line_number + 1))?;
            let key = key.trim();
            if !matches!(key, "name" | "version" | "entry") {
                return Err(format!("Неизвестное поле манифеста '{key}'"));
            }
            let raw = raw.trim();
            if raw.len() < 2 || !raw.starts_with('"') || !raw.ends_with('"') {
                return Err(format!("Значение '{key}' должно быть строкой в кавычках"));
            }
            if values
                .insert(key.to_owned(), raw[1..raw.len() - 1].to_owned())
                .is_some()
            {
                return Err(format!("Поле '{key}' указано повторно"));
            }
        }
        let name = values
            .remove("name")
            .ok_or("В манифесте отсутствует name")?;
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err("Имя проекта может содержать только ASCII буквы, цифры, '-' и '_'".into());
        }
        let version = values
            .remove("version")
            .ok_or("В манифесте отсутствует version")?;
        if version.is_empty() {
            return Err("Версия проекта не должна быть пустой".into());
        }
        let entry = PathBuf::from(
            values
                .remove("entry")
                .ok_or("В манифесте отсутствует entry")?,
        );
        if entry.as_os_str().is_empty()
            || entry.is_absolute()
            || entry
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err("entry должен быть относительным путём внутри проекта".into());
        }
        Ok(Self {
            name,
            version,
            entry,
        })
    }
}

pub fn init(root: &Path) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|e| format!("Не удалось создать каталог проекта: {e}"))?;
    let manifest = root.join("hryuk.toml");
    if manifest.exists() {
        return Err(format!("Проект уже существует: {}", manifest.display()));
    }
    let name = root
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("hryuk-project");
    let safe_name: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let safe_name = if safe_name.trim_matches('-').is_empty() {
        "hryuk-project"
    } else {
        safe_name.trim_matches('-')
    };
    let source = root.join("src").join("main.hryk");
    if source.exists() {
        return Err(format!("Файл уже существует: {}", source.display()));
    }
    for scaffold_file in [root.join("README.md"), root.join(".gitignore")] {
        if scaffold_file.exists() {
            return Err(format!("Файл уже существует: {}", scaffold_file.display()));
        }
    }
    fs::create_dir_all(source.parent().expect("source has parent"))
        .map_err(|e| format!("Не удалось создать src: {e}"))?;
    fs::write(
        &manifest,
        format!(
            "[package]\nname = \"{safe_name}\"\nversion = \"0.1.0\"\nentry = \"src/main.hryk\"\n"
        ),
    )
    .map_err(|e| format!("Не удалось записать манифест: {e}"))?;
    fs::write(
        root.join("README.md"),
        format!(
            "# {safe_name}\n\nПроект HRYUK. Требуется установленный [HRYUK CLI](https://github.com/adminproxmox-afk/hryuk-lang).\n\nПроверить и запустить из каталога проекта:\n\n```sh\nhryuk check src/main.hryk\nhryuk run .\nhryuk build .\n```\n\nСборка создаёт `target/{safe_name}.hbc`.\n"
        ),
    )
    .map_err(|e| format!("Не удалось создать README.md: {e}"))?;
    fs::write(root.join(".gitignore"), "/target/\n")
        .map_err(|e| format!("Не удалось создать .gitignore: {e}"))?;
    fs::write(&source, "КРИК \"Привет из HRYUK!\"\n")
        .map_err(|e| format!("Не удалось создать точку входа: {e}"))?;
    Ok(())
}

pub fn build(root: &Path) -> Result<PathBuf, String> {
    let root =
        fs::canonicalize(root).map_err(|e| format!("Не удалось открыть каталог проекта: {e}"))?;
    let manifest_path = root.join("hryuk.toml");
    let text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Не удалось прочитать {}: {e}", manifest_path.display()))?;
    let manifest = Manifest::parse(&text)?;
    let entry = root.join(&manifest.entry);
    let entry = fs::canonicalize(&entry).map_err(|e| {
        format!(
            "Не удалось открыть точку входа {}: {e}",
            manifest.entry.display()
        )
    })?;
    if !entry.starts_with(&root) {
        return Err("Точка входа должна находиться внутри каталога проекта".into());
    }
    let mut loader = ModuleLoader {
        root: &root,
        loaded: HashSet::new(),
        active: Vec::new(),
        source_override: None,
    };
    let ast = loader.load(&entry)?;
    let bytecode = Compiler::compile(&ast).map_err(|e| e.to_string())?;
    let bytes = bytecode.to_bytes()?;
    let output_dir = root.join("target");
    fs::create_dir_all(&output_dir).map_err(|e| format!("Не удалось создать target: {e}"))?;
    let output = output_dir.join(format!("{}.hbc", manifest.name));
    fs::write(&output, bytes).map_err(|e| format!("Не удалось записать байткод: {e}"))?;
    Ok(output)
}

pub fn load_source(entry: &Path) -> Result<Vec<crate::parser::Stmt>, String> {
    let entry = fs::canonicalize(entry)
        .map_err(|e| format!("Не удалось открыть {}: {e}", entry.display()))?;
    let root = entry.parent().ok_or("Исходный файл не имеет каталога")?;
    ModuleLoader {
        root,
        loaded: HashSet::new(),
        active: Vec::new(),
        source_override: None,
    }
    .load(&entry)
}

/// Loads a source module graph while using the editor's current (possibly unsaved) entry text.
pub fn load_source_with_override(
    entry: &Path,
    source: &str,
) -> Result<Vec<crate::parser::Stmt>, String> {
    let entry = fs::canonicalize(entry)
        .map_err(|e| format!("Не удалось открыть {}: {e}", entry.display()))?;
    let root = entry.parent().ok_or("Исходный файл не имеет каталога")?;
    ModuleLoader {
        root,
        loaded: HashSet::new(),
        active: Vec::new(),
        source_override: Some((entry.clone(), source.to_owned())),
    }
    .load(&entry)
}

struct ModuleLoader<'a> {
    root: &'a Path,
    loaded: HashSet<PathBuf>,
    active: Vec<PathBuf>,
    source_override: Option<(PathBuf, String)>,
}

impl ModuleLoader<'_> {
    fn load(&mut self, file: &Path) -> Result<Vec<crate::parser::Stmt>, String> {
        let file = fs::canonicalize(file)
            .map_err(|e| format!("Не удалось открыть модуль {}: {e}", file.display()))?;
        if !file.starts_with(self.root) {
            return Err(format!(
                "Модуль вне каталога проекта запрещён: {}",
                file.display()
            ));
        }
        if self.active.contains(&file) {
            let mut cycle = self
                .active
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>();
            cycle.push(file.display().to_string());
            return Err(format!("Обнаружен цикл импорта: {}", cycle.join(" -> ")));
        }
        if self.loaded.contains(&file) {
            return Ok(Vec::new());
        }
        if !matches!(
            file.extension().and_then(|ext| ext.to_str()),
            Some("hryk" | "hry")
        ) {
            return Err(format!(
                "Исходный модуль должен иметь расширение .hryk или .hry: {}",
                file.display()
            ));
        }
        self.active.push(file.clone());
        let result = (|| {
            let source = match &self.source_override {
                Some((entry, text)) if entry == &file => text.clone(),
                _ => fs::read_to_string(&file)
                    .map_err(|e| format!("Не удалось прочитать модуль {}: {e}", file.display()))?,
            };
            let tokens = Lexer::tokenize(&source)
                .map_err(|e| source_diagnostic(&file, &source, e.line, e.column, 1, &e.message))?;
            let mut statements = Parser::new(tokens)
                .parse()
                .map_err(|e| source_diagnostic(&file, &source, e.line, e.column, 1, &e.message))?;
            for statement in &mut statements {
                set_source(statement, &file);
            }
            let mut expanded = Vec::new();
            for statement in statements {
                if let crate::parser::StmtKind::Import(path) = &statement.kind {
                    let imported_path = Path::new(path);
                    if imported_path.is_absolute() {
                        return Err(format!("Абсолютный путь импорта запрещён: {path}"));
                    }
                    let target = file.parent().unwrap_or(self.root).join(imported_path);
                    expanded.extend(self.load(&target)?);
                } else {
                    expanded.push(statement);
                }
            }
            Ok(expanded)
        })();
        self.active.pop();
        if result.is_ok() {
            self.loaded.insert(file);
        }
        result
    }
}

fn source_diagnostic(
    path: &Path,
    source: &str,
    line: usize,
    column: usize,
    length: usize,
    message: &str,
) -> String {
    let number = line.saturating_sub(1);
    let text = source.lines().nth(number).unwrap_or("");
    let prefix: String = text
        .chars()
        .take(column.saturating_sub(1))
        .map(|c| if c == '\t' { '\t' } else { ' ' })
        .collect();
    let underline = "^".repeat(
        length.max(1).min(
            text.chars()
                .count()
                .saturating_sub(column.saturating_sub(1))
                .max(1),
        ),
    );
    format!(
        "{}:{}:{}: {}\n  {} | {}\n  {} | {}{}",
        path.display(),
        line,
        column,
        message,
        line,
        text,
        " ".repeat(line.to_string().len()),
        prefix,
        underline
    )
}

fn set_source(statement: &mut crate::parser::Stmt, path: &Path) {
    statement.source = Some(path.to_owned());
    use crate::parser::StmtKind;
    let children: Vec<&mut crate::parser::Stmt> = match &mut statement.kind {
        StmtKind::If {
            then_branch,
            else_branch,
            ..
        } => then_branch.iter_mut().chain(else_branch).collect(),
        StmtKind::While { body, .. }
        | StmtKind::For { body, .. }
        | StmtKind::ForEach { body, .. }
        | StmtKind::Function { body, .. } => body.iter_mut().collect(),
        StmtKind::Try { body, handler, .. } => body.iter_mut().chain(handler).collect(),
        _ => Vec::new(),
    };
    for child in children {
        set_source(child, path);
    }
}
