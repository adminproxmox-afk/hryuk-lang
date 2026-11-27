use eframe::egui::{self, Color32, FontId, TextFormat, text::LayoutJob};
use hryuk::{Analyzer, Bytecode, Compiler, Lexer, Parser, Vm};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    sync::atomic::{AtomicBool, Ordering},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Instant,
};

fn main() -> eframe::Result {
    let root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(default_root);
    let (root, initial_file) = if root.is_file() {
        let file = fs::canonicalize(&root).unwrap_or(root);
        (
            file.parent().unwrap_or(Path::new(".")).to_path_buf(),
            Some(file),
        )
    } else {
        (fs::canonicalize(&root).unwrap_or(root), None)
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([800.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "HRYUK Studio",
        options,
        Box::new(move |cc| Ok(Box::new(Studio::new(cc, root, initial_file)))),
    )
}

fn default_root() -> PathBuf {
    let current = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if current.join("Cargo.toml").is_file() {
        return fs::canonicalize(&current).unwrap_or(current);
    }
    if let Ok(executable) = std::env::current_exe() {
        for ancestor in executable.ancestors().skip(1) {
            if ancestor.join("Cargo.toml").is_file() {
                return ancestor.to_path_buf();
            }
        }
    }
    current
}

fn settings_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    base.join("hryuk-studio").join("settings.ini")
}

fn configure_theme(ctx: &egui::Context, light: bool) {
    let mut visuals = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    visuals.selection.bg_fill = Color32::from_rgb(38, 112, 190);
    visuals.widgets.active.bg_fill = Color32::from_rgb(47, 104, 166);
    visuals.widgets.hovered.bg_fill = if light {
        Color32::from_rgb(224, 233, 243)
    } else {
        Color32::from_rgb(51, 58, 69)
    };
    visuals.panel_fill = if light {
        Color32::from_rgb(248, 249, 251)
    } else {
        Color32::from_rgb(30, 33, 39)
    };
    ctx.set_visuals(visuals);
}

fn file_kind_icon(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("hryk") => "λ",
        Some("rs") => "R",
        Some("toml") => "⚙",
        Some("md") => "M",
        Some("json") => "{}",
        Some("hbc") => "◈",
        _ => "·",
    }
}

struct Document {
    path: PathBuf,
    text: String,
    saved_text: String,
    revision: u64,
}

impl Document {
    fn load(path: PathBuf) -> Result<Self, String> {
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("Не удалось открыть {}: {error}", path.display()))?;
        Ok(Self {
            path,
            saved_text: text.clone(),
            text,
            revision: 0,
        })
    }

    fn is_dirty(&self) -> bool {
        self.text != self.saved_text
    }
}

struct Studio {
    root: PathBuf,
    documents: Vec<Document>,
    file_entries: Arc<Vec<(PathBuf, usize, bool)>>,
    collapsed_directories: HashSet<PathBuf>,
    active: usize,
    selected: Option<PathBuf>,
    output: String,
    history: Vec<RunRecord>,
    status: String,
    path_input: String,
    new_file_name: String,
    new_folder_name: String,
    rename_input: String,
    search_text: String,
    replace_text: String,
    font_size: f32,
    light_theme: bool,
    worker_tx: Sender<WorkerResult>,
    worker_rx: Receiver<WorkerResult>,
    prompt_rx: Receiver<String>,
    stream_rx: Receiver<String>,
    input_tx: Option<Sender<String>>,
    input_prompt: Option<String>,
    input_buffer: String,
    cancel: Option<Arc<AtomicBool>>,
    running: bool,
    error: Option<(PathBuf, usize, usize, String)>,
    pending_goto: Option<(PathBuf, usize, usize)>,
    show_delete_confirmation: bool,
    pending_navigation: Option<Navigation>,
    editor_cache: EditorLayoutCache,
    editor_cursor: usize,
    editor_cursor_line: usize,
    editor_cursor_path: Option<PathBuf>,
    activity: Activity,
    bottom_tab: BottomTab,
    sidebar_width: f32,
    bottom_height: f32,
    tab_width: usize,
    palette_open: bool,
    quick_open: bool,
    palette_query: String,
    project_search: String,
    project_search_results: Vec<SearchResult>,
    bytecode_view: String,
    terminal_command: String,
    terminal_output: String,
    terminal_running: bool,
    terminal_tx: Sender<TerminalMessage>,
    terminal_rx: Receiver<TerminalMessage>,
    sidebar_visible: bool,
    bottom_visible: bool,
    editor_cursor_column: usize,
    last_action: Option<Action>,
    settings_path: PathBuf,
    focus_search: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Activity {
    Explorer,
    Search,
    Modules,
    Project,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BottomTab {
    Problems,
    Output,
    Terminal,
    DebugConsole,
    Bytecode,
}

#[derive(Clone)]
struct SearchResult {
    path: PathBuf,
    line: usize,
    excerpt: String,
}

enum TerminalMessage {
    Finished(String),
}

#[derive(Default)]
struct EditorLayoutCache {
    path: Option<PathBuf>,
    revision: u64,
    width: u32,
    font_size: u32,
    galley: Option<Arc<egui::Galley>>,
}

struct RunRecord {
    label: String,
    output: String,
    error: Option<String>,
}

#[derive(Clone)]
enum Navigation {
    OpenFile(PathBuf),
    OpenRoot(PathBuf),
    ActivateTab(usize),
    CloseTab(usize),
}

impl Studio {
    fn new(
        _cc: &eframe::CreationContext<'_>,
        root: PathBuf,
        initial_file: Option<PathBuf>,
    ) -> Self {
        let (worker_tx, worker_rx) = mpsc::channel();
        let (_prompt_tx, prompt_rx) = mpsc::channel();
        let (_stream_tx, stream_rx) = mpsc::channel();
        let (terminal_tx, terminal_rx) = mpsc::channel();
        let settings_path = settings_path();
        let preferences = fs::read_to_string(&settings_path).unwrap_or_default();
        let preference = |key: &str| {
            preferences.lines().find_map(|line| {
                let (name, value) = line.split_once('=')?;
                (name == key).then_some(value)
            })
        };
        let mut app = Self {
            root,
            documents: Vec::new(),
            file_entries: Arc::new(Vec::new()),
            collapsed_directories: HashSet::new(),
            active: 0,
            selected: None,
            output: String::new(),
            history: Vec::new(),
            status: "Готово".into(),
            path_input: String::new(),
            new_file_name: String::new(),
            new_folder_name: String::new(),
            rename_input: String::new(),
            search_text: String::new(),
            replace_text: String::new(),
            font_size: preference("font_size")
                .and_then(|value| value.parse().ok())
                .unwrap_or(16.0),
            light_theme: preference("light_theme") == Some("true"),
            worker_tx,
            worker_rx,
            prompt_rx,
            stream_rx,
            input_tx: None,
            input_prompt: None,
            input_buffer: String::new(),
            cancel: None,
            running: false,
            error: None,
            pending_goto: None,
            show_delete_confirmation: false,
            pending_navigation: None,
            editor_cache: EditorLayoutCache::default(),
            editor_cursor: 0,
            editor_cursor_line: 0,
            editor_cursor_path: None,
            activity: Activity::Explorer,
            bottom_tab: BottomTab::Output,
            sidebar_width: preference("sidebar_width")
                .and_then(|value| value.parse::<f32>().ok())
                .map(|value| value.clamp(250.0, 320.0))
                .unwrap_or(280.0),
            bottom_height: preference("bottom_height")
                .and_then(|value| value.parse().ok())
                .unwrap_or(190.0),
            tab_width: preference("tab_width")
                .and_then(|value| value.parse().ok())
                .unwrap_or(4),
            palette_open: false,
            quick_open: false,
            palette_query: String::new(),
            project_search: String::new(),
            project_search_results: Vec::new(),
            bytecode_view: String::new(),
            terminal_command: String::new(),
            terminal_output: String::new(),
            terminal_running: false,
            terminal_tx,
            terminal_rx,
            sidebar_visible: preference("sidebar_visible") != Some("false"),
            bottom_visible: preference("bottom_visible") != Some("false"),
            editor_cursor_column: 1,
            last_action: None,
            settings_path,
            focus_search: false,
        };
        configure_theme(&_cc.egui_ctx, app.light_theme);
        app.refresh_files();
        if let Some(file) = initial_file {
            app.open_file(file);
        } else if let Some(file) = app.first_source_file() {
            app.open_file(file);
        }
        app
    }

    fn document(&self) -> Option<&Document> {
        self.documents.get(self.active)
    }

    fn document_mut(&mut self) -> Option<&mut Document> {
        self.documents.get_mut(self.active)
    }

    fn refresh_files(&mut self) {
        let mut entries = Vec::new();
        collect_entries(&self.root, &self.root, 0, &mut entries);
        self.file_entries = Arc::new(entries);
        self.collapsed_directories
            .retain(|path| path.starts_with(&self.root));
    }

    fn search_project(&mut self) {
        self.project_search_results.clear();
        let query = self.project_search.to_lowercase();
        if query.is_empty() {
            self.status = "Введите запрос для поиска по проекту".into();
            return;
        }
        for (path, _, is_dir) in self.file_entries.iter() {
            if *is_dir {
                continue;
            }
            let Ok(source) = fs::read_to_string(path) else {
                continue;
            };
            for (index, line) in source.lines().enumerate() {
                if line.to_lowercase().contains(&query) {
                    self.project_search_results.push(SearchResult {
                        path: path.clone(),
                        line: index + 1,
                        excerpt: line.trim().to_owned(),
                    });
                    if self.project_search_results.len() >= 500 {
                        break;
                    }
                }
            }
            if self.project_search_results.len() >= 500 {
                break;
            }
        }
        self.status = format!("Совпадений: {}", self.project_search_results.len());
    }

    fn run_terminal_command(&mut self) {
        let command = self.terminal_command.trim().to_owned();
        if command.is_empty() || self.terminal_running {
            return;
        }
        self.terminal_command.clear();
        self.terminal_output.push_str(&format!("\n> {command}\n"));
        self.terminal_running = true;
        let root = self.root.clone();
        let tx = self.terminal_tx.clone();
        thread::spawn(move || {
            #[cfg(windows)]
            let result = std::process::Command::new("cmd")
                .args(["/C", &command])
                .current_dir(root)
                .output();
            #[cfg(not(windows))]
            let result = std::process::Command::new("sh")
                .args(["-lc", &command])
                .current_dir(root)
                .output();
            let text = match result {
                Ok(output) => {
                    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
                    if !output.stderr.is_empty() {
                        text.push_str(&String::from_utf8_lossy(&output.stderr));
                    }
                    if let Some(code) = output.status.code() {
                        text.push_str(&format!("\n[exit {code}]\n"));
                    }
                    text
                }
                Err(error) => format!("Не удалось запустить команду: {error}\n"),
            };
            let _ = tx.send(TerminalMessage::Finished(text));
        });
    }

    fn poll_terminal(&mut self) {
        while let Ok(message) = self.terminal_rx.try_recv() {
            match message {
                TerminalMessage::Finished(output) => {
                    self.terminal_output.push_str(&output);
                    self.terminal_running = false;
                }
            }
        }
    }

    fn open_file(&mut self, path: PathBuf) {
        let path = if path.is_absolute() {
            path
        } else {
            self.root.join(path)
        };
        let path = fs::canonicalize(&path).unwrap_or(path);
        let already_active = self
            .document()
            .is_some_and(|document| document.path == path);
        if !already_active && self.documents.iter().any(Document::is_dirty) {
            self.pending_navigation = Some(Navigation::OpenFile(path));
            return;
        }
        self.open_file_now(path);
    }

    fn open_file_now(&mut self, path: PathBuf) {
        if let Some(index) = self.documents.iter().position(|doc| doc.path == path) {
            self.active = index;
            return;
        }
        match Document::load(path) {
            Ok(doc) => {
                self.documents.push(doc);
                self.active = self.documents.len() - 1;
                self.status = "Файл открыт".into();
            }
            Err(error) => self.status = error,
        }
    }

    fn first_source_file(&self) -> Option<PathBuf> {
        let mut files = Vec::new();
        collect_files(&self.root, &self.root, &mut files);
        files
            .into_iter()
            .find(|path| path.extension().is_some_and(|ext| ext == "hryk"))
    }

    fn save_active(&mut self) {
        let Some(doc) = self.document_mut() else {
            return;
        };
        match fs::write(&doc.path, &doc.text) {
            Ok(()) => {
                doc.saved_text.clone_from(&doc.text);
                self.status = format!("Сохранено: {}", doc.path.display());
            }
            Err(error) => self.status = format!("Ошибка сохранения: {error}"),
        }
    }

    fn resolve_navigation(&mut self, save_changes: bool) {
        if save_changes {
            for document in &mut self.documents {
                if document.is_dirty() {
                    match fs::write(&document.path, &document.text) {
                        Ok(()) => document.saved_text.clone_from(&document.text),
                        Err(error) => {
                            self.status = format!(
                                "Не удалось сохранить {}: {error}",
                                document.path.display()
                            );
                            return;
                        }
                    }
                }
            }
        }
        let Some(navigation) = self.pending_navigation.take() else {
            return;
        };
        match navigation {
            Navigation::OpenFile(path) => self.open_file_now(path),
            Navigation::OpenRoot(path) => {
                self.root = path;
                self.documents.clear();
                self.active = 0;
                self.selected = None;
                self.collapsed_directories.clear();
                self.refresh_files();
                if let Some(file) = self.first_source_file() {
                    self.open_file_now(file);
                }
                self.status = format!("Проект открыт: {}", self.root.display());
            }
            Navigation::ActivateTab(index) => {
                if index < self.documents.len() {
                    self.active = index;
                }
            }
            Navigation::CloseTab(index) => self.close_tab_now(index),
        }
    }

    fn start_worker(&mut self, action: Action) {
        if self.running {
            return;
        }
        let Some(doc) = self.document() else {
            self.status = "Откройте исходный файл .hryk".into();
            return;
        };
        let source = doc.text.clone();
        let path = doc.path.clone();
        let tx = self.worker_tx.clone();
        let (prompt_tx, prompt_rx) = mpsc::channel();
        let (stream_tx, stream_rx) = mpsc::channel();
        let (input_tx, input_rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.prompt_rx = prompt_rx;
        self.stream_rx = stream_rx;
        self.input_tx = Some(input_tx);
        self.input_prompt = None;
        self.input_buffer.clear();
        self.cancel = Some(cancel.clone());
        self.output.clear();
        self.running = true;
        self.last_action = Some(action);
        self.error = None;
        self.status = match action {
            Action::Run => "Выполняется программа…".into(),
            Action::Check => "Проверяется программа…".into(),
            Action::Compile => "Собирается байткод…".into(),
            Action::RunBytecode => "Запускается .hbc…".into(),
        };
        thread::spawn(move || {
            let started = Instant::now();
            let result = execute_action(
                action,
                source,
                path.clone(),
                prompt_tx,
                input_rx,
                stream_tx,
                cancel,
            );
            let elapsed = started.elapsed().as_millis();
            let worker_result = match result {
                Ok(output) => WorkerResult {
                    path,
                    output,
                    elapsed_ms: elapsed,
                    error: None,
                },
                Err(error) => WorkerResult {
                    path,
                    output: String::new(),
                    elapsed_ms: elapsed,
                    error: Some(error),
                },
            };
            let _ = tx.send(worker_result);
        });
    }

    fn poll_worker(&mut self) {
        while let Ok(line) = self.stream_rx.try_recv() {
            if !self.output.is_empty() {
                self.output.push('\n');
            }
            self.output.push_str(&line);
        }
        if let Ok(prompt) = self.prompt_rx.try_recv() {
            self.input_prompt = Some(prompt);
        }
        match self.worker_rx.try_recv() {
            Ok(result) => {
                if matches!(
                    self.last_action,
                    Some(Action::Compile | Action::RunBytecode)
                ) {
                    let bytecode_path = result.path.with_extension("hbc");
                    self.bytecode_view = fs::read(&bytecode_path)
                        .ok()
                        .and_then(|bytes| Bytecode::from_bytes(&bytes).ok())
                        .map(|bytecode| hryuk::disassemble(&bytecode))
                        .unwrap_or_else(|| "Сначала соберите программу в .hbc".into());
                }
                self.running = false;
                self.input_tx = None;
                self.cancel = None;
                self.input_prompt = None;
                if !result.output.is_empty() {
                    self.output = result.output;
                }
                if let Some(error) = result.error {
                    let (path, line, column) =
                        parse_diagnostic(&error).unwrap_or((result.path.clone(), 1, 1));
                    self.error = Some((path, line, column, error.clone()));
                    self.status = format!("Ошибка · {} мс", result.elapsed_ms);
                    self.push_history(
                        format!(
                            "{} · {} мс · ошибка",
                            result.path.display(),
                            result.elapsed_ms
                        ),
                        format!("{}\n{error}", self.output),
                        Some(error),
                    );
                } else {
                    self.error = None;
                    self.status = format!("Готово · {} мс", result.elapsed_ms);
                    self.push_history(
                        format!("{} · {} мс", result.path.display(), result.elapsed_ms),
                        self.output.clone(),
                        None,
                    );
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.running = false;
                self.status = "Рабочий поток завершился неожиданно".into();
            }
        }
    }

    fn push_history(&mut self, label: String, output: String, error: Option<String>) {
        self.history.push(RunRecord {
            label,
            output,
            error,
        });
        if self.history.len() > 20 {
            self.history.remove(0);
        }
    }

    fn create_file(&mut self) {
        let name = self.new_file_name.trim();
        if name.is_empty() || Path::new(name).components().count() != 1 {
            self.status = "Введите имя файла без пути".into();
            return;
        }
        let path = self.root.join(name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => {
                self.new_file_name.clear();
                self.refresh_files();
                self.open_file(path);
            }
            Err(error) => self.status = format!("Не удалось создать файл: {error}"),
        }
    }

    fn rename_selected(&mut self) {
        let Some(selected) = self.selected.clone() else {
            return;
        };
        let name = self.rename_input.trim();
        if name.is_empty() || Path::new(name).components().count() != 1 {
            self.status = "Введите новое имя без пути".into();
            return;
        }
        let Some(parent) = selected.parent() else {
            return;
        };
        let target = parent.join(name);
        match fs::rename(&selected, &target) {
            Ok(()) => {
                for doc in &mut self.documents {
                    if doc.path == selected || doc.path.starts_with(&selected) {
                        let suffix = doc.path.strip_prefix(&selected).unwrap_or(Path::new(""));
                        doc.path = target.join(suffix);
                        doc.saved_text = doc.text.clone();
                    }
                }
                self.selected = Some(target);
                self.refresh_files();
                self.rename_input.clear();
                self.status = "Переименовано".into();
            }
            Err(error) => self.status = format!("Не удалось переименовать: {error}"),
        }
    }

    fn delete_selected(&mut self) {
        let Some(selected) = self.selected.clone() else {
            return;
        };
        if selected == self.root || !selected.starts_with(&self.root) {
            self.status = "Нельзя удалить корень проекта".into();
            return;
        }
        let result = if selected.is_dir() {
            fs::remove_dir_all(&selected)
        } else {
            fs::remove_file(&selected)
        };
        match result {
            Ok(()) => {
                self.documents
                    .retain(|doc| doc.path != selected && !doc.path.starts_with(&selected));
                self.active = self.active.min(self.documents.len().saturating_sub(1));
                self.selected = None;
                self.refresh_files();
                self.status = "Удалено".into();
            }
            Err(error) => self.status = format!("Не удалось удалить: {error}"),
        }
    }

    fn create_folder(&mut self) {
        let name = self.new_folder_name.trim();
        if name.is_empty() || Path::new(name).components().count() != 1 {
            self.status = "Введите имя папки без пути".into();
            return;
        }
        match fs::create_dir(self.root.join(name)) {
            Ok(()) => {
                self.new_folder_name.clear();
                self.refresh_files();
                self.status = "Папка создана".into();
            }
            Err(error) => self.status = format!("Не удалось создать папку: {error}"),
        }
    }

    fn replace_all(&mut self) {
        if self.search_text.is_empty() {
            self.status = "Введите текст для поиска".into();
            return;
        }
        let search = self.search_text.clone();
        let replacement = self.replace_text.clone();
        if let Some(doc) = self.document_mut() {
            let count = doc.text.matches(&search).count();
            doc.text = doc.text.replace(&search, &replacement);
            doc.revision = doc.revision.wrapping_add(1);
            self.status = format!("Заменено вхождений: {count}");
        }
    }

    fn search_in_active(&mut self, backwards: bool) {
        if self.search_text.is_empty() {
            return;
        }
        let Some(doc) = self.document() else {
            return;
        };
        let matches: Vec<usize> = doc
            .text
            .match_indices(&self.search_text)
            .map(|(byte, _)| byte)
            .collect();
        if matches.is_empty() {
            self.status = "Совпадений не найдено".into();
            return;
        }
        let cursor_byte = doc
            .text
            .char_indices()
            .nth(self.editor_cursor)
            .map(|(byte, _)| byte)
            .unwrap_or(doc.text.len());
        let target = if backwards {
            matches
                .iter()
                .rev()
                .copied()
                .find(|byte| *byte < cursor_byte)
                .unwrap_or(*matches.last().unwrap())
        } else {
            matches
                .iter()
                .copied()
                .find(|byte| *byte > cursor_byte)
                .unwrap_or(matches[0])
        };
        let before = &doc.text[..target];
        let line = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let column = before
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .chars()
            .count()
            + 1;
        self.pending_goto = Some((doc.path.clone(), line, column));
    }

    fn close_tab(&mut self, index: usize) {
        if index >= self.documents.len() {
            return;
        }
        if self.documents[index].is_dirty() {
            self.pending_navigation = Some(Navigation::CloseTab(index));
        } else {
            self.close_tab_now(index);
        }
    }

    fn close_tab_now(&mut self, index: usize) {
        self.documents.remove(index);
        self.active = if self.documents.is_empty() {
            0
        } else if index < self.active {
            self.active - 1
        } else {
            self.active.min(self.documents.len() - 1)
        };
    }

    fn open_document_at(&mut self, path: PathBuf, line: usize, column: usize) {
        self.open_file(path.clone());
        self.pending_goto = Some((path, line, column));
    }

    fn show_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        match self.activity {
            Activity::Explorer => {
                ui.horizontal(|ui| {
                    ui.heading("Проводник");
                    if ui
                        .small_button("↻")
                        .on_hover_text("Обновить дерево")
                        .clicked()
                    {
                        self.refresh_files();
                    }
                });
                ui.small(self.root.file_name().unwrap_or_default().to_string_lossy());
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_file_name)
                            .hint_text("Имя файла…")
                            .desired_width(150.0),
                    )
                    .on_hover_text("Имя файла в корне проекта");
                    if ui
                        .small_button("+ Файл")
                        .on_hover_text("Создать файл")
                        .clicked()
                    {
                        self.create_file();
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_folder_name)
                            .hint_text("Имя папки…")
                            .desired_width(150.0),
                    )
                    .on_hover_text("Имя папки в корне проекта");
                    if ui
                        .small_button("+ Папка")
                        .on_hover_text("Создать папку")
                        .clicked()
                    {
                        self.create_folder();
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let entries = Arc::clone(&self.file_entries);
                    for (path, depth, is_dir) in entries.iter() {
                        if has_collapsed_parent(path, &self.root, &self.collapsed_directories) {
                            continue;
                        }
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        let icon = if *is_dir {
                            if self.collapsed_directories.contains(path) {
                                "▸"
                            } else {
                                "▾"
                            }
                        } else {
                            file_kind_icon(path)
                        };
                        let label = format!("{}{}  {}", "  ".repeat((*depth).min(8)), icon, name);
                        let response = ui.selectable_label(
                            self.selected.as_deref() == Some(path.as_path()),
                            label,
                        );
                        if response.clicked() {
                            self.selected = Some(path.clone());
                            if *is_dir {
                                if !self.collapsed_directories.remove(path) {
                                    self.collapsed_directories.insert(path.clone());
                                }
                            } else if path.extension().is_some_and(|ext| ext == "hryk") {
                                self.open_file(path.clone());
                            }
                        }
                        response.context_menu(|ui| {
                            if ui.button("Открыть").clicked() {
                                if path.extension().is_some_and(|ext| ext == "hryk") {
                                    self.open_file(path.clone());
                                }
                                ui.close();
                            }
                            if ui.button("Переименовать…").clicked() {
                                self.selected = Some(path.clone());
                                self.rename_input = path
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned();
                                ui.close();
                            }
                            if ui.button("Удалить…").clicked() {
                                self.selected = Some(path.clone());
                                self.show_delete_confirmation = true;
                                ui.close();
                            }
                        });
                    }
                });
                if let Some(path) = self.selected.clone() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut self.rename_input);
                        if ui.small_button("Переименовать").clicked() {
                            self.rename_selected();
                        }
                    });
                    if !path.starts_with(&self.root) {
                        self.selected = None;
                    }
                }
            }
            Activity::Search => {
                ui.heading("Поиск в проекте");
                ui.add_space(8.0);
                ui.text_edit_singleline(&mut self.project_search);
                if ui.button("Найти · Enter").clicked()
                    || (ui.ctx().input(|input| input.key_pressed(egui::Key::Enter))
                        && ui.memory(|memory| memory.focused().is_some()))
                {
                    self.search_project();
                }
                ui.separator();
                let mut open_result = None;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for result in &self.project_search_results {
                        let name = result
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy();
                        if ui
                            .selectable_label(
                                false,
                                format!("{name}:{}  {}", result.line, result.excerpt),
                            )
                            .clicked()
                        {
                            open_result = Some((result.path.clone(), result.line));
                        }
                    }
                });
                if let Some((path, line)) = open_result {
                    self.open_document_at(path, line, 1);
                }
            }
            Activity::Modules => {
                ui.heading("Модули");
                ui.small("Исходники HRYUK в этом проекте");
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let entries = Arc::clone(&self.file_entries);
                    for (path, _, is_dir) in entries.iter() {
                        if !*is_dir && path.extension().is_some_and(|ext| ext == "hryk") {
                            let name = path
                                .strip_prefix(&self.root)
                                .unwrap_or(path)
                                .display()
                                .to_string();
                            if ui.selectable_label(false, name).clicked() {
                                self.open_file(path.clone());
                            }
                        }
                    }
                });
            }
            Activity::Project => {
                ui.heading("Проект");
                ui.separator();
                ui.label("Папка проекта");
                ui.monospace(self.root.display().to_string());
                ui.add_space(8.0);
                ui.text_edit_singleline(&mut self.path_input);
                if ui.button("Открыть папку").clicked() {
                    let path = PathBuf::from(self.path_input.trim());
                    if path.is_dir() {
                        if let Ok(root) = fs::canonicalize(path) {
                            self.pending_navigation = Some(Navigation::OpenRoot(root));
                            if !self.documents.iter().any(Document::is_dirty) {
                                self.resolve_navigation(false);
                            }
                        }
                    } else {
                        self.status = "Выберите существующую папку".into();
                    }
                    self.path_input.clear();
                }
                ui.separator();
                ui.label("Манифест");
                ui.monospace(if self.root.join("hryuk.toml").is_file() {
                    "hryuk.toml найден"
                } else {
                    "hryuk.toml отсутствует"
                });
                ui.add_space(8.0);
                if ui.button("Проверить текущий файл").clicked() {
                    self.start_worker(Action::Check);
                }
                if ui.button("Собрать текущий файл").clicked() {
                    self.start_worker(Action::Compile);
                }
            }
            Activity::Settings => {
                ui.heading("Настройки");
                ui.separator();
                ui.label("Оформление");
                if ui
                    .selectable_label(!self.light_theme, "Тёмная тема")
                    .clicked()
                {
                    self.light_theme = false;
                    configure_theme(ui.ctx(), false);
                }
                if ui
                    .selectable_label(self.light_theme, "Светлая тема")
                    .clicked()
                {
                    self.light_theme = true;
                    configure_theme(ui.ctx(), true);
                }
                ui.separator();
                ui.label(format!("Размер шрифта: {:.0} px", self.font_size));
                ui.add(egui::Slider::new(&mut self.font_size, 11.0..=28.0));
                ui.label("Ширина табуляции");
                egui::ComboBox::from_id_salt("tab-width")
                    .selected_text(format!("{} пробела", self.tab_width))
                    .show_ui(ui, |ui| {
                        for width in [2, 4, 8] {
                            ui.selectable_value(
                                &mut self.tab_width,
                                width,
                                format!("{width} пробела"),
                            );
                        }
                    });
            }
        }
    }

    fn show_bottom_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (tab, label) in [
                (BottomTab::Problems, "Проблемы"),
                (BottomTab::Output, "Вывод"),
                (BottomTab::Terminal, "Терминал"),
                (BottomTab::DebugConsole, "Консоль отладки"),
                (BottomTab::Bytecode, "Байткод"),
            ] {
                if ui.selectable_label(self.bottom_tab == tab, label).clicked() {
                    self.bottom_tab = tab;
                }
            }
            ui.separator();
            if ui.small_button("Очистить").clicked() {
                match self.bottom_tab {
                    BottomTab::Output | BottomTab::Problems => {
                        self.output.clear();
                        self.error = None;
                    }
                    BottomTab::Terminal => self.terminal_output.clear(),
                    BottomTab::DebugConsole => self.history.clear(),
                    BottomTab::Bytecode => self.bytecode_view.clear(),
                }
            }
        });
        ui.separator();
        match self.bottom_tab {
            BottomTab::Problems => {
                if let Some((path, line, column, message)) = self.error.clone() {
                    if ui
                        .link(format!(
                            "{}:{}:{}  {message}",
                            path.file_name().unwrap_or_default().to_string_lossy(),
                            line,
                            column
                        ))
                        .clicked()
                    {
                        self.open_document_at(path, line, column);
                    }
                } else {
                    ui.colored_label(Color32::from_rgb(137, 196, 142), "Нет проблем");
                }
            }
            BottomTab::Output => {
                if let Some((_, _, _, message)) = &self.error {
                    ui.colored_label(Color32::from_rgb(235, 104, 104), message);
                }
                if let Some(prompt) = self.input_prompt.clone() {
                    ui.horizontal(|ui| {
                        ui.label(prompt);
                        let input = ui.text_edit_singleline(&mut self.input_buffer);
                        let submit = ui.button("Отправить").clicked()
                            || (input.lost_focus()
                                && ui.input(|state| state.key_pressed(egui::Key::Enter)));
                        if submit {
                            if let Some(tx) = &self.input_tx {
                                let _ = tx.send(std::mem::take(&mut self.input_buffer));
                            }
                            self.input_prompt = None;
                        }
                    });
                }
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.monospace(if self.output.is_empty() {
                            "Вывод программы появится здесь"
                        } else {
                            &self.output
                        });
                    });
            }
            BottomTab::Terminal => {
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.monospace(if self.terminal_output.is_empty() {
                            "Команды запускаются в папке текущего проекта"
                        } else {
                            &self.terminal_output
                        });
                    });
                ui.horizontal(|ui| {
                    ui.label("$");
                    let input = ui.text_edit_singleline(&mut self.terminal_command);
                    let run = ui
                        .add_enabled(!self.terminal_running, egui::Button::new("Выполнить"))
                        .clicked()
                        || (input.lost_focus()
                            && ui.input(|state| state.key_pressed(egui::Key::Enter)));
                    if run {
                        self.run_terminal_command();
                    }
                    if self.terminal_running {
                        ui.spinner();
                    }
                });
            }
            BottomTab::DebugConsole => {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for record in self.history.iter().rev() {
                        ui.strong(&record.label);
                        if let Some(error) = &record.error {
                            ui.colored_label(Color32::from_rgb(235, 104, 104), error);
                        } else {
                            ui.monospace(if record.output.is_empty() {
                                "(без вывода)"
                            } else {
                                &record.output
                            });
                        }
                        ui.separator();
                    }
                });
            }
            BottomTab::Bytecode => {
                egui::ScrollArea::both().show(ui, |ui| {
                    ui.monospace(if self.bytecode_view.is_empty() {
                        "Соберите .hbc, чтобы посмотреть инструкции"
                    } else {
                        &self.bytecode_view
                    });
                });
            }
        }
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        if let Some(parent) = self.settings_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let preferences = format!(
            "font_size={}\nlight_theme={}\nsidebar_width={}\nbottom_height={}\ntab_width={}\nsidebar_visible={}\nbottom_visible={}\n",
            self.font_size,
            self.light_theme,
            self.sidebar_width,
            self.bottom_height,
            self.tab_width,
            self.sidebar_visible,
            self.bottom_visible,
        );
        let _ = fs::write(&self.settings_path, preferences);
    }
}

impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_worker();
        self.poll_terminal();
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.palette_open = false;
            self.quick_open = false;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::S) && (i.modifiers.command || i.modifiers.ctrl)) {
            self.save_active();
        }
        if ctx.input(|i| {
            i.key_pressed(egui::Key::P)
                && (i.modifiers.command || i.modifiers.ctrl)
                && i.modifiers.shift
        }) {
            self.palette_open = true;
            self.quick_open = false;
            self.palette_query.clear();
        } else if ctx
            .input(|i| i.key_pressed(egui::Key::P) && (i.modifiers.command || i.modifiers.ctrl))
        {
            self.palette_open = false;
            self.quick_open = true;
            self.palette_query.clear();
        }
        if ctx.input(|i| {
            i.key_pressed(egui::Key::F)
                && (i.modifiers.command || i.modifiers.ctrl)
                && i.modifiers.shift
        }) {
            self.activity = Activity::Search;
            self.sidebar_visible = true;
        }
        if ctx.input(|i| {
            i.key_pressed(egui::Key::F)
                && (i.modifiers.command || i.modifiers.ctrl)
                && !i.modifiers.shift
        }) {
            self.focus_search = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F5)) {
            self.start_worker(Action::Run);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::W) && (i.modifiers.command || i.modifiers.ctrl))
            && !self.documents.is_empty()
        {
            self.close_tab(self.active);
        }

        egui::Panel::top("main-menu").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("HRYUK");
                ui.menu_button("Файл", |ui| {
                    if ui.button("Сохранить  Ctrl+S").clicked() {
                        self.save_active();
                        ui.close();
                    }
                    if ui.button("Закрыть вкладку  Ctrl+W").clicked() && !self.documents.is_empty()
                    {
                        self.close_tab(self.active);
                        ui.close();
                    }
                });
                ui.menu_button("Правка", |ui| {
                    if ui.button("Поиск в файле  Ctrl+F").clicked() {
                        ui.close();
                    }
                    if ui.button("Поиск по проекту  Ctrl+Shift+F").clicked() {
                        self.activity = Activity::Search;
                        ui.close();
                    }
                });
                ui.menu_button("Вид", |ui| {
                    if ui.button("Командная палитра  Ctrl+Shift+P").clicked() {
                        self.palette_open = true;
                        self.quick_open = false;
                        ui.close();
                    }
                    if ui.button("Быстрое открытие  Ctrl+P").clicked() {
                        self.palette_open = false;
                        self.quick_open = true;
                        ui.close();
                    }
                    if ui.button("Показать/скрыть боковую панель").clicked()
                    {
                        self.sidebar_visible = !self.sidebar_visible;
                        ui.close();
                    }
                    if ui.button("Показать/скрыть нижнюю панель").clicked()
                    {
                        self.bottom_visible = !self.bottom_visible;
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("Сохранить").clicked() {
                    self.save_active();
                }
                if ui
                    .add_enabled(!self.running, egui::Button::new("▶ Запуск · F5"))
                    .clicked()
                {
                    self.start_worker(Action::Run);
                }
                if ui
                    .add_enabled(!self.running, egui::Button::new("✓ Проверить"))
                    .clicked()
                {
                    self.start_worker(Action::Check);
                }
                if ui
                    .add_enabled(!self.running, egui::Button::new("Собрать .hbc"))
                    .clicked()
                {
                    self.start_worker(Action::Compile);
                }
                if ui
                    .add_enabled(!self.running, egui::Button::new("Запустить .hbc"))
                    .clicked()
                {
                    self.start_worker(Action::RunBytecode);
                }
                if self.running
                    && ui.button("Остановить").clicked()
                    && let Some(cancel) = &self.cancel
                {
                    cancel.store(true, Ordering::Relaxed);
                }
                if !self.sidebar_visible && ui.button("Проводник").clicked() {
                    self.sidebar_visible = true;
                }
                if !self.bottom_visible && ui.button("Панель").clicked() {
                    self.bottom_visible = true;
                }
            });
        });
        if self.sidebar_visible {
            let sidebar = egui::Panel::left("workspace-sidebar")
                .resizable(true)
                .default_size(self.sidebar_width)
                .min_size(180.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            for (activity, icon, label) in [
                                (Activity::Explorer, "▤", "Проводник"),
                                (Activity::Search, "⌕", "Поиск"),
                                (Activity::Modules, "◇", "Модули"),
                                (Activity::Project, "▦", "Проект"),
                                (Activity::Settings, "⚙", "Настройки"),
                            ] {
                                if ui
                                    .selectable_label(self.activity == activity, icon)
                                    .on_hover_text(label)
                                    .clicked()
                                {
                                    self.activity = activity;
                                }
                            }
                            if ui
                                .small_button("‹")
                                .on_hover_text("Скрыть боковую панель")
                                .clicked()
                            {
                                self.sidebar_visible = false;
                            }
                        });
                        ui.separator();
                        ui.vertical(|ui| self.show_sidebar(ui));
                    });
                });
            self.sidebar_width = sidebar.response.rect.width();
        }

        egui::Panel::bottom("status-bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                let file = self
                    .documents
                    .get(self.active)
                    .map(|doc| {
                        doc.path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    })
                    .unwrap_or_else(|| "Нет файла".into());
                ui.label(format!("●  {file}"));
                ui.separator();
                ui.label(format!(
                    "Строка {}, столбец {}",
                    self.editor_cursor_line + 1,
                    self.editor_cursor_column
                ));
                ui.separator();
                ui.label(format!("{} пробела", self.tab_width));
                ui.separator();
                ui.label(if self.running {
                    "Выполняется…"
                } else {
                    &self.status
                });
                if ui
                    .small_button("▂")
                    .on_hover_text("Скрыть нижнюю панель")
                    .clicked()
                {
                    self.bottom_visible = false;
                }
            });
        });
        if self.bottom_visible {
            let bottom = egui::Panel::bottom("tool-panel")
                .resizable(true)
                .default_size(self.bottom_height)
                .min_size(110.0)
                .max_size(420.0)
                .show(ui, |ui| self.show_bottom_panel(ui));
            self.bottom_height = bottom.response.rect.height();
        }

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut close_tab = None;
                for index in 0..self.documents.len() {
                    let dirty = self.documents[index].is_dirty();
                    let name = self.documents[index]
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy();
                    let text = format!("{}{}", name, if dirty { " ●" } else { "" });
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            if ui.selectable_label(self.active == index, text).clicked() {
                                if self.active != index
                                    && self.documents.iter().any(Document::is_dirty)
                                {
                                    self.pending_navigation = Some(Navigation::ActivateTab(index));
                                } else {
                                    self.active = index;
                                }
                            }
                            if ui.small_button("×").clicked() {
                                close_tab = Some(index);
                            }
                        });
                    });
                }
                if let Some(index) = close_tab {
                    self.close_tab(index);
                }
                ui.separator();
                if ui.small_button("A−").clicked() {
                    self.font_size = (self.font_size - 1.0).max(10.0);
                }
                if ui.small_button("A+").clicked() {
                    self.font_size = (self.font_size + 1.0).min(30.0);
                }
                if ui
                    .small_button(if self.light_theme {
                        "Тёмная тема"
                    } else {
                        "Светлая тема"
                    })
                    .clicked()
                {
                    self.light_theme = !self.light_theme;
                    configure_theme(&ctx, self.light_theme);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Найти");
                let mut search_field = egui::TextEdit::singleline(&mut self.search_text)
                    .id_salt("editor-search")
                    .hint_text("Текст для поиска")
                    .desired_width(170.0);
                if self.focus_search {
                    search_field = search_field.cursor_at_end(true);
                }
                let search = ui.add(search_field);
                if self.focus_search {
                    search.request_focus();
                    self.focus_search = false;
                }
                let next = ui.button("След.").clicked()
                    || (search.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter)));
                let previous = ui.button("Пред.").clicked();
                ui.label("Заменить на");
                ui.add(
                    egui::TextEdit::singleline(&mut self.replace_text)
                        .hint_text("Замена")
                        .desired_width(150.0),
                );
                if ui.button("Заменить всё").clicked() {
                    self.replace_all();
                }
                if next {
                    self.search_in_active(false);
                } else if previous {
                    self.search_in_active(true);
                }
            });
            ui.separator();
            let font_size = self.font_size;
            let pending_goto = self.pending_goto.take();
            let mut keep_goto = None;
            let editor_cache = &mut self.editor_cache;
            let editor_cursor = &mut self.editor_cursor;
            let editor_cursor_line = &mut self.editor_cursor_line;
            let editor_cursor_path = &mut self.editor_cursor_path;
            if let Some(doc) = self.documents.get_mut(self.active) {
                let document_path = doc.path.clone();
                let revision = doc.revision;
                if editor_cursor_path.as_ref() != Some(&document_path) {
                    *editor_cursor_path = Some(document_path.clone());
                    *editor_cursor = usize::MAX;
                    *editor_cursor_line = 0;
                }
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            let font_id = FontId::monospace(font_size);
                            let line_height = ui.fonts_mut(|fonts| fonts.row_height(&font_id))
                                + ui.spacing().extra_text_line_spacing;
                            let line_count = doc.text.lines().count().max(1);
                            let (gutter, _) = ui.allocate_exact_size(
                                egui::vec2(44.0, line_count as f32 * line_height),
                                egui::Sense::hover(),
                            );
                            let painter = ui.painter_at(gutter);
                            painter.rect_filled(
                                gutter,
                                0.0,
                                if self.light_theme {
                                    Color32::from_rgb(245, 246, 248)
                                } else {
                                    Color32::from_rgb(27, 29, 35)
                                },
                            );
                            let cursor_line = *editor_cursor_line;
                            let clip = ui.clip_rect().intersect(gutter);
                            let first = (((clip.top() - gutter.top()) / line_height).floor()
                                as usize)
                                .min(line_count);
                            let last = (((clip.bottom() - gutter.top()) / line_height).ceil()
                                as usize)
                                .min(line_count);
                            if (first..last).contains(&cursor_line) {
                                let top = gutter.top() + cursor_line as f32 * line_height;
                                painter.rect_filled(
                                    egui::Rect::from_min_size(
                                        egui::pos2(gutter.left(), top),
                                        egui::vec2(gutter.width(), line_height),
                                    ),
                                    0.0,
                                    if self.light_theme {
                                        Color32::from_rgb(222, 229, 238)
                                    } else {
                                        Color32::from_rgb(48, 53, 64)
                                    },
                                );
                            }
                            for line in first..last {
                                painter.text(
                                    egui::pos2(
                                        gutter.right() - 8.0,
                                        gutter.top() + (line as f32 + 0.5) * line_height,
                                    ),
                                    egui::Align2::RIGHT_CENTER,
                                    (line + 1).to_string(),
                                    FontId::monospace(font_size - 1.0),
                                    Color32::from_rgb(100, 110, 125),
                                );
                            }
                            let mut layouter =
                                |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap_width: f32| {
                                    let width = wrap_width.to_bits();
                                    let size = font_size.to_bits();
                                    let source = text.as_str();
                                    if editor_cache.path.as_deref() != Some(document_path.as_path())
                                        || editor_cache.revision != revision
                                        || editor_cache.width != width
                                        || editor_cache.font_size != size
                                        || editor_cache.galley.is_none()
                                    {
                                        let mut job = highlight(source, font_size);
                                        job.wrap.max_width = wrap_width;
                                        editor_cache.galley =
                                            Some(ui.fonts_mut(|fonts| fonts.layout_job(job)));
                                        editor_cache.path = Some(document_path.clone());
                                        editor_cache.revision = revision;
                                        editor_cache.width = width;
                                        editor_cache.font_size = size;
                                    }
                                    Arc::clone(editor_cache.galley.as_ref().unwrap())
                                };
                            let mut editor = egui::TextEdit::multiline(&mut doc.text)
                                .id_salt(("hryuk-source-editor", doc.path.clone()))
                                .font(font_id)
                                .desired_width(f32::INFINITY)
                                .min_size(ui.available_size())
                                .desired_rows(line_count.max(1))
                                .code_editor()
                                .layouter(&mut layouter)
                                .show(ui);
                            if let Some(cursor) = editor.cursor_range {
                                let mut index: usize = cursor.primary.index.into();
                                let did_change = editor.response.changed();
                                let enter_pressed =
                                    ctx.input(|input| input.key_pressed(egui::Key::Enter));
                                let typed_pair = ctx.input(|input| {
                                    input.events.iter().find_map(|event| match event {
                                        egui::Event::Text(text) if text.chars().count() == 1 => {
                                            text.chars().next().and_then(pair_for)
                                        }
                                        _ => None,
                                    })
                                });
                                if editor.response.has_focus() && did_change {
                                    if let Some((open, close)) = typed_pair
                                        && text_char_at(&doc.text, index.saturating_sub(1))
                                            == Some(open)
                                        && text_char_at(&doc.text, index) != Some(close)
                                        && (open != '"'
                                            || !unclosed_quote_before(
                                                &doc.text,
                                                index.saturating_sub(1),
                                            ))
                                    {
                                        insert_at_char(&mut doc.text, index, close);
                                    } else if enter_pressed
                                        && text_char_at(&doc.text, index.saturating_sub(1))
                                            == Some('\n')
                                    {
                                        let indentation =
                                            indentation_after_newline(&doc.text, index);
                                        if !indentation.is_empty() {
                                            insert_str_at_char(&mut doc.text, index, &indentation);
                                            index += indentation.chars().count();
                                        }
                                    }
                                    if index != cursor.primary.index.into() {
                                        editor.state.cursor.set_char_range(Some(
                                            egui::text::CCursorRange::one(
                                                egui::text::CCursor::new(index),
                                            ),
                                        ));
                                        editor.state.clone().store(&ctx, editor.response.id);
                                    }
                                }
                                if *editor_cursor != index {
                                    *editor_cursor = index;
                                    *editor_cursor_line = doc
                                        .text
                                        .chars()
                                        .take(index)
                                        .filter(|character| *character == '\n')
                                        .count();
                                    self.editor_cursor_column = doc
                                        .text
                                        .chars()
                                        .take(index)
                                        .collect::<Vec<_>>()
                                        .into_iter()
                                        .rev()
                                        .take_while(|character| *character != '\n')
                                        .count()
                                        + 1;
                                }
                            }
                            if editor.response.changed() {
                                doc.revision = doc.revision.wrapping_add(1);
                            }
                            if let Some((path, line, column)) = pending_goto.clone() {
                                if doc.path == path {
                                    let char_index = char_index_at(&doc.text, line, column);
                                    *editor_cursor = char_index;
                                    *editor_cursor_line = line.saturating_sub(1);
                                    editor.state.cursor.set_char_range(Some(
                                        egui::text::CCursorRange::one(egui::text::CCursor::new(
                                            char_index,
                                        )),
                                    ));
                                    editor.state.store(&ctx, editor.response.id);
                                    editor.response.request_focus();
                                } else {
                                    keep_goto = Some((path, line, column));
                                }
                            }
                        });
                    });
            } else {
                ui.centered_and_justified(|ui| ui.label("Откройте папку проекта или файл .hryk"));
            }
            if self.pending_goto.is_none() {
                self.pending_goto = keep_goto;
            }
        });

        if self.palette_open {
            egui::Window::new("Командная палитра")
                .id(egui::Id::unique("command-palette"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
                .show(&ctx, |ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.palette_query)
                            .hint_text("Введите команду…")
                            .desired_width(430.0),
                    );
                    response.request_focus();
                    ui.separator();
                    for (name, action) in [
                        ("Запустить программу", 0),
                        ("Проверить текущий файл", 1),
                        ("Собрать байткод", 2),
                        ("Запустить байткод", 3),
                        ("Сохранить файл", 4),
                        ("Переключить тему", 5),
                        ("Показать проводник", 6),
                        ("Показать панель вывода", 7),
                    ] {
                        if name
                            .to_lowercase()
                            .contains(&self.palette_query.to_lowercase())
                            && ui.selectable_label(false, name).clicked()
                        {
                            match action {
                                0 => self.start_worker(Action::Run),
                                1 => self.start_worker(Action::Check),
                                2 => self.start_worker(Action::Compile),
                                3 => self.start_worker(Action::RunBytecode),
                                4 => self.save_active(),
                                5 => {
                                    self.light_theme = !self.light_theme;
                                    configure_theme(&ctx, self.light_theme);
                                }
                                6 => self.sidebar_visible = true,
                                7 => self.bottom_visible = true,
                                _ => {}
                            }
                            self.palette_open = false;
                        }
                    }
                });
        }
        if self.quick_open {
            let mut quick_open_path = None;
            egui::Window::new("Быстрое открытие")
                .id(egui::Id::unique("quick-open"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
                .show(&ctx, |ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.palette_query)
                            .hint_text("Имя файла проекта…")
                            .desired_width(430.0),
                    );
                    response.request_focus();
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            for (path, _, is_dir) in self.file_entries.iter() {
                                if !is_dir {
                                    let label = path
                                        .strip_prefix(&self.root)
                                        .unwrap_or(path)
                                        .display()
                                        .to_string();
                                    if label
                                        .to_lowercase()
                                        .contains(&self.palette_query.to_lowercase())
                                        && ui.selectable_label(false, &label).clicked()
                                    {
                                        quick_open_path = Some(path.clone());
                                        self.quick_open = false;
                                    }
                                }
                            }
                        });
                });
            if let Some(path) = quick_open_path {
                self.open_file(path);
            }
        }

        if self.show_delete_confirmation {
            egui::Window::new("Удалить элемент проекта?")
                .collapsible(false)
                .resizable(false)
                .show(&ctx, |ui| {
                    ui.label("Удалённый файл или каталог нельзя восстановить из Studio.");
                    ui.horizontal(|ui| {
                        if ui.button("Удалить").clicked() {
                            self.show_delete_confirmation = false;
                            self.delete_selected();
                        }
                        if ui.button("Отмена").clicked() {
                            self.show_delete_confirmation = false;
                        }
                    });
                });
        }
        if self.pending_navigation.is_some() {
            egui::Window::new("Несохранённые изменения")
                .collapsible(false)
                .resizable(false)
                .show(&ctx, |ui| {
                    ui.label("Сохранить изменения во всех открытых файлах перед переходом?");
                    ui.horizontal(|ui| {
                        if ui.button("Сохранить всё").clicked() {
                            self.resolve_navigation(true);
                        }
                        if ui.button("Не сохранять").clicked() {
                            self.resolve_navigation(false);
                        }
                        if ui.button("Отмена").clicked() {
                            self.pending_navigation = None;
                        }
                    });
                });
        }
        if self.running {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        if self.terminal_running {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Run,
    Check,
    Compile,
    RunBytecode,
}

struct WorkerResult {
    path: PathBuf,
    output: String,
    elapsed_ms: u128,
    error: Option<String>,
}

fn execute_action(
    action: Action,
    source: String,
    path: PathBuf,
    prompt_tx: Sender<String>,
    input_rx: Receiver<String>,
    stream_tx: Sender<String>,
    cancel: Arc<AtomicBool>,
) -> Result<String, String> {
    if matches!(action, Action::RunBytecode) {
        let bytecode_path = path.with_extension("hbc");
        let bytes = fs::read(&bytecode_path)
            .map_err(|error| format!("Не удалось открыть {}: {error}", bytecode_path.display()))?;
        let bytecode = Bytecode::from_bytes(&bytes).map_err(|error| error.to_string())?;
        return Vm::new(bytecode)
            .run_with_console(prompt_tx, input_rx, stream_tx, cancel)
            .map(|lines| lines.join("\n"))
            .map_err(|error| format_vm_error(error, &bytecode_path));
    }
    let statements = if fs::read_to_string(&path).ok().as_deref() == Some(source.as_str()) {
        hryuk::project::load_source(&path)?
    } else {
        let tokens = Lexer::tokenize(&source).map_err(|error| {
            format!(
                "{}:{}:{}: {error}",
                path.display(),
                error.line,
                error.column
            )
        })?;
        let statements = Parser::new(tokens).parse().map_err(|error| {
            format!(
                "{}:{}:{}: {error}",
                path.display(),
                error.line,
                error.column
            )
        })?;
        if statements
            .iter()
            .any(|statement| matches!(statement.kind, hryuk::parser::StmtKind::Import(_)))
        {
            return Err(format!(
                "{}: Сохраните файл перед запуском: изменённый буфер содержит ИМПОРТ",
                path.display()
            ));
        }
        statements
    };
    Analyzer::analyze(&statements).map_err(|error| {
        format!(
            "{}:{}:{}: {error}",
            error.source.as_deref().unwrap_or(&path).display(),
            error.line,
            error.column
        )
    })?;
    if matches!(action, Action::Check) {
        return Ok("Проверка пройдена".into());
    }
    let bytecode = Compiler::compile(&statements).map_err(|error| {
        format!(
            "{}:{}:{}: {error}",
            error.source.as_deref().unwrap_or(&path).display(),
            error.line,
            error.column
        )
    })?;
    if matches!(action, Action::Compile) {
        let artifact = path.with_extension("hbc");
        let bytes = bytecode.to_bytes().map_err(|error| error.to_string())?;
        fs::write(&artifact, bytes)
            .map_err(|error| format!("Не удалось записать {}: {error}", artifact.display()))?;
        return Ok(format!("Собрано: {}", artifact.display()));
    }
    Vm::new(bytecode)
        .run_with_console(prompt_tx, input_rx, stream_tx, cancel)
        .map(|lines| lines.join("\n"))
        .map_err(|error| format_vm_error(error, &path))
}

fn collect_files(root: &Path, directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut entries = entries.filter_map(Result::ok).collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if should_skip_entry(root, &path, is_dir) {
            continue;
        }
        if is_dir {
            collect_files(root, &path, files);
        } else {
            files.push(path);
        }
    }
}

fn collect_entries(
    root: &Path,
    directory: &Path,
    depth: usize,
    entries: &mut Vec<(PathBuf, usize, bool)>,
) {
    let Ok(read_dir) = fs::read_dir(directory) else {
        return;
    };
    let mut children = read_dir.filter_map(Result::ok).collect::<Vec<_>>();
    children.sort_by_key(|entry| entry.file_name());
    for child in children {
        let path = child.path();
        let is_dir = child.file_type().is_ok_and(|kind| kind.is_dir());
        if should_skip_entry(root, &path, is_dir) {
            continue;
        }
        entries.push((path.clone(), depth, is_dir));
        if is_dir {
            collect_entries(root, &path, depth + 1, entries);
        }
    }
}

fn should_skip_entry(root: &Path, path: &Path, is_dir: bool) -> bool {
    if !path.starts_with(root)
        || path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'))
    {
        return true;
    }
    is_dir
        && path.file_name().is_some_and(|name| {
            matches!(
                name.to_string_lossy().as_ref(),
                "target" | "node_modules" | "vendor"
            )
        })
}

fn has_collapsed_parent(path: &Path, root: &Path, collapsed: &HashSet<PathBuf>) -> bool {
    path.ancestors()
        .take_while(|ancestor| *ancestor != root)
        .any(|ancestor| collapsed.contains(ancestor))
}

fn pair_for(character: char) -> Option<(char, char)> {
    match character {
        '(' => Some(('(', ')')),
        '[' => Some(('[', ']')),
        '"' => Some(('"', '"')),
        _ => None,
    }
}

fn text_char_at(text: &str, index: usize) -> Option<char> {
    text.chars().nth(index)
}

fn unclosed_quote_before(text: &str, cursor: usize) -> bool {
    let mut quotes = 0;
    let mut escaped = false;
    for character in text.chars().take(cursor) {
        if character == '"' && !escaped {
            quotes += 1;
        }
        if character == '\\' {
            escaped = !escaped;
        } else {
            escaped = false;
        }
    }
    quotes % 2 == 1
}

fn char_index_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(byte, _)| byte)
}

fn insert_at_char(text: &mut String, index: usize, character: char) {
    insert_str_at_char(text, index, &character.to_string());
}

fn insert_str_at_char(text: &mut String, index: usize, insertion: &str) {
    let byte = char_index_to_byte(text, index);
    text.insert_str(byte, insertion);
}

fn indentation_after_newline(text: &str, cursor: usize) -> String {
    let before_newline = text
        .chars()
        .take(cursor.saturating_sub(1))
        .collect::<String>();
    let line = before_newline.rsplit('\n').next().unwrap_or_default();
    let existing: String = line
        .chars()
        .take_while(|character| matches!(character, ' ' | '\t'))
        .collect();
    let statement = line.trim();
    let opens_block = statement.ends_with("ТОГДА")
        || ["ПОКА ", "ДЛЯ ", "ФУНКЦИЯ ", "ПОПЫТКА", "СПАСАЙСЯ "]
            .iter()
            .any(|keyword| statement.starts_with(keyword));
    if opens_block {
        format!("{existing}    ")
    } else {
        existing
    }
}

fn parse_diagnostic(message: &str) -> Option<(PathBuf, usize, usize)> {
    let mut pieces = message.rsplitn(4, ':');
    let _ = pieces.next()?;
    let column = pieces.next()?.parse().ok()?;
    let line = pieces.next()?.parse().ok()?;
    let path = pieces.next()?;
    Some((PathBuf::from(path), line, column))
}

fn format_vm_error(error: hryuk::VmError, fallback: &Path) -> String {
    let path = error.source.as_deref().unwrap_or(fallback);
    format!(
        "{}:{}:{}: {}",
        path.display(),
        error.line,
        error.column,
        error.message
    )
}

fn char_index_at(text: &str, line: usize, column: usize) -> usize {
    let line = line.max(1);
    let column = column.max(1);
    text.lines()
        .take(line - 1)
        .map(|line| line.chars().count() + 1)
        .sum::<usize>()
        + column.saturating_sub(1)
}

fn highlight(source: &str, font_size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let default = TextFormat {
        font_id: FontId::monospace(font_size),
        color: Color32::from_rgb(216, 222, 233),
        ..Default::default()
    };
    let Some(tokens) = Lexer::tokenize(source).ok() else {
        job.append(source, 0.0, default);
        return job;
    };
    let mut cursor = 0;
    for token in tokens {
        let start = token.span.start.min(source.len());
        let end = token.span.end.min(source.len());
        if start < cursor || end < start {
            continue;
        }
        if cursor < start {
            job.append(&source[cursor..start], 0.0, default.clone());
        }
        if start == end {
            continue;
        }
        let color = match token.kind {
            hryuk::TokenKind::Let
            | hryuk::TokenKind::If
            | hryuk::TokenKind::Then
            | hryuk::TokenKind::Else
            | hryuk::TokenKind::While
            | hryuk::TokenKind::For
            | hryuk::TokenKind::Each
            | hryuk::TokenKind::In
            | hryuk::TokenKind::From
            | hryuk::TokenKind::To
            | hryuk::TokenKind::Function
            | hryuk::TokenKind::Return
            | hryuk::TokenKind::End
            | hryuk::TokenKind::Try
            | hryuk::TokenKind::Catch
            | hryuk::TokenKind::Import
            | hryuk::TokenKind::Break
            | hryuk::TokenKind::Continue
            | hryuk::TokenKind::Assert
            | hryuk::TokenKind::Error
            | hryuk::TokenKind::ProgramEnd => Color32::from_rgb(198, 160, 246),
            hryuk::TokenKind::String(_) => Color32::from_rgb(163, 190, 140),
            hryuk::TokenKind::Number(_)
            | hryuk::TokenKind::True
            | hryuk::TokenKind::False
            | hryuk::TokenKind::Null => Color32::from_rgb(208, 135, 112),
            hryuk::TokenKind::Identifier(_) => Color32::from_rgb(136, 192, 208),
            _ => default.color,
        };
        let format = TextFormat {
            color,
            ..default.clone()
        };
        job.append(&source[start..end], 0.0, format);
        cursor = end;
    }
    if cursor < source.len() {
        job.append(&source[cursor..], 0.0, default);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_diagnostics_with_windows_drive_prefix() {
        assert_eq!(
            parse_diagnostic("E:\\work\\main.hryk:12:7: неизвестное имя"),
            Some((PathBuf::from("E:\\work\\main.hryk"), 12, 7))
        );
        assert_eq!(parse_diagnostic("Runtime failure at 4:2"), None);
    }

    #[test]
    fn studio_finds_workspace_when_started_from_a_packaged_app_directory() {
        assert!(default_root().join("Cargo.toml").is_file());
    }

    #[test]
    fn maps_line_and_unicode_column_to_editor_cursor() {
        assert_eq!(char_index_at("abc\nхрюк", 2, 3), 6);
        assert_eq!(char_index_at("abc", 0, 0), 0);
    }

    #[test]
    fn studio_actions_use_core_for_check_run_and_bytecode() {
        let root = std::env::temp_dir().join(format!(
            "hryuk-studio-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let source_path = root.join("main.hryk");
        let source = "КРИК 20 + 22";
        fs::write(&source_path, source).unwrap();
        let (prompt_tx, _prompt_rx) = mpsc::channel();
        let (_input_tx, input_rx) = mpsc::channel();
        let (stream_tx, _stream_rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        assert_eq!(
            execute_action(
                Action::Check,
                source.into(),
                source_path.clone(),
                prompt_tx,
                input_rx,
                stream_tx,
                cancel
            )
            .unwrap(),
            "Проверка пройдена"
        );
        let (prompt_tx, _prompt_rx) = mpsc::channel();
        let (_input_tx, input_rx) = mpsc::channel();
        let (stream_tx, _stream_rx) = mpsc::channel();
        assert_eq!(
            execute_action(
                Action::Run,
                source.into(),
                source_path.clone(),
                prompt_tx,
                input_rx,
                stream_tx,
                Arc::new(AtomicBool::new(false))
            )
            .unwrap(),
            "42"
        );
        let (prompt_tx, _prompt_rx) = mpsc::channel();
        let (_input_tx, input_rx) = mpsc::channel();
        let (stream_tx, _stream_rx) = mpsc::channel();
        execute_action(
            Action::Compile,
            source.into(),
            source_path.clone(),
            prompt_tx,
            input_rx,
            stream_tx,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        let (prompt_tx, _prompt_rx) = mpsc::channel();
        let (_input_tx, input_rx) = mpsc::channel();
        let (stream_tx, _stream_rx) = mpsc::channel();
        assert_eq!(
            execute_action(
                Action::RunBytecode,
                source.into(),
                source_path.clone(),
                prompt_tx,
                input_rx,
                stream_tx,
                Arc::new(AtomicBool::new(false))
            )
            .unwrap(),
            "42"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn project_explorer_skips_generated_directories() {
        let root = std::env::temp_dir().join(format!(
            "hryuk-studio-tree-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("target/debug/deps")).unwrap();
        fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        fs::write(root.join("src/main.hryk"), "КРИК 1").unwrap();
        fs::write(root.join("target/debug/deps/large-file"), "ignored").unwrap();
        fs::write(root.join("node_modules/pkg/index.js"), "ignored").unwrap();
        let mut entries = Vec::new();

        collect_entries(&root, &root, 0, &mut entries);

        assert!(
            entries
                .iter()
                .any(|(path, _, _)| path.ends_with("src/main.hryk"))
        );
        assert!(
            !entries
                .iter()
                .any(|(path, _, _)| path.starts_with(root.join("target")))
        );
        assert!(
            !entries
                .iter()
                .any(|(path, _, _)| path.starts_with(root.join("node_modules")))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn collapsing_a_project_folder_hides_its_descendants() {
        let root = PathBuf::from("/project");
        let collapsed = HashSet::from([root.join("src")]);

        assert!(has_collapsed_parent(
            &root.join("src/main.hryk"),
            &root,
            &collapsed
        ));
        assert!(!has_collapsed_parent(
            &root.join("examples/hello.hryk"),
            &root,
            &collapsed
        ));
    }

    #[test]
    fn editor_assistance_pairs_brackets_and_quotes() {
        assert_eq!(pair_for('('), Some(('(', ')')));
        assert_eq!(pair_for('['), Some(('[', ']')));
        assert_eq!(pair_for('"'), Some(('"', '"')));
        assert_eq!(pair_for('x'), None);

        let mut text = "функция()".to_owned();
        insert_at_char(&mut text, 8, ')');
        assert_eq!(text, "функция())");
    }

    #[test]
    fn editor_indentation_continues_and_nests_hryuk_blocks() {
        let block = "ЕСЛИ истина ТОГДА\n";
        let nested = "    КРИК 1\n";
        let end = "КОНЕЦ\n";
        assert_eq!(
            indentation_after_newline(block, block.chars().count()),
            "    "
        );
        assert_eq!(
            indentation_after_newline(nested, nested.chars().count()),
            "    "
        );
        assert_eq!(indentation_after_newline(end, end.chars().count()), "");
    }
}
