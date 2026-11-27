use eframe::egui::{self, Color32, FontId, TextFormat, text::LayoutJob};
use hryuk::{Analyzer, Bytecode, Compiler, Lexer, Parser, Vm};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Instant,
};

fn main() -> eframe::Result {
    let root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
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

struct Document {
    path: PathBuf,
    text: String,
    saved_text: String,
}

impl Document {
    fn load(path: PathBuf) -> Result<Self, String> {
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("Не удалось открыть {}: {error}", path.display()))?;
        Ok(Self {
            path,
            saved_text: text.clone(),
            text,
        })
    }

    fn is_dirty(&self) -> bool {
        self.text != self.saved_text
    }
}

struct Studio {
    root: PathBuf,
    documents: Vec<Document>,
    active: usize,
    selected: Option<PathBuf>,
    output: String,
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
    show_delete_confirmation: bool,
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
        let mut app = Self {
            root,
            documents: Vec::new(),
            active: 0,
            selected: None,
            output: String::new(),
            status: "Готово".into(),
            path_input: String::new(),
            new_file_name: String::new(),
            new_folder_name: String::new(),
            rename_input: String::new(),
            search_text: String::new(),
            replace_text: String::new(),
            font_size: 16.0,
            light_theme: false,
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
            show_delete_confirmation: false,
        };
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

    fn open_file(&mut self, path: PathBuf) {
        let path = if path.is_absolute() {
            path
        } else {
            self.root.join(path)
        };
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
                self.running = false;
                self.input_tx = None;
                self.cancel = None;
                self.input_prompt = None;
                if !result.output.is_empty() {
                    self.output = result.output;
                }
                if let Some(error) = result.error {
                    let (line, column) = parse_location(&error);
                    self.error = Some((result.path, line, column, error.clone()));
                    self.status = format!("Ошибка · {} мс", result.elapsed_ms);
                } else {
                    self.error = None;
                    self.status = format!("Готово · {} мс", result.elapsed_ms);
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.running = false;
                self.status = "Рабочий поток завершился неожиданно".into();
            }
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
            self.status = format!("Заменено вхождений: {count}");
        }
    }
}

impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_worker();
        if ctx.input(|i| i.key_pressed(egui::Key::S) && i.modifiers.command) {
            self.save_active();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F5)) {
            self.start_worker(Action::Run);
        }

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("HRYUK Studio");
                ui.separator();
                if ui.button("Сохранить · Ctrl+S").clicked() {
                    self.save_active();
                }
                if ui
                    .add_enabled(!self.running, egui::Button::new("▶ Запуск · F5"))
                    .clicked()
                {
                    self.start_worker(Action::Run);
                }
                if ui
                    .add_enabled(!self.running, egui::Button::new("Проверить"))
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
                if self.running && ui.button("Остановить").clicked() {
                    if let Some(cancel) = &self.cancel {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
                ui.separator();
                ui.label(&self.status);
            });
        });

        egui::Panel::left("project")
            .resizable(true)
            .default_size(250.0)
            .show(ui, |ui| {
                ui.heading("ПРОЕКТ");
                ui.small(self.root.display().to_string());
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.path_input);
                    if ui.button("Открыть").clicked() {
                        let path = PathBuf::from(self.path_input.trim());
                        if path.is_dir() {
                            self.root = path;
                            self.documents.clear();
                            self.active = 0;
                            if let Some(file) = self.first_source_file() {
                                self.open_file(file);
                            }
                        } else {
                            self.open_file(path);
                        }
                        self.path_input.clear();
                    }
                });
                ui.separator();
                let mut files = Vec::new();
                collect_entries(&self.root, &self.root, 0, &mut files);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (path, depth, is_dir) in files {
                        let label = path
                            .strip_prefix(&self.root)
                            .unwrap_or(&path)
                            .display()
                            .to_string();
                        let selected = self.selected.as_deref() == Some(path.as_path());
                        let indentation = "  ".repeat(depth.min(8));
                        let icon = if is_dir { "▸ " } else { "  " };
                        if ui
                            .selectable_label(selected, format!("{indentation}{icon}{label}"))
                            .clicked()
                        {
                            self.selected = Some(path.clone());
                            if path.extension().is_some_and(|ext| ext == "hryk") {
                                self.open_file(path);
                            }
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.new_file_name);
                    if ui.button("+ Файл").clicked() {
                        self.create_file();
                    }
                });
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.new_folder_name);
                    if ui.button("+ Папка").clicked() {
                        self.create_folder();
                    }
                });
                if self
                    .selected
                    .as_ref()
                    .is_some_and(|path| path.starts_with(&self.root))
                {
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut self.rename_input);
                        if ui.button("Переименовать").clicked() {
                            self.rename_selected();
                        }
                        if ui.button("Удалить").clicked() {
                            self.show_delete_confirmation = true;
                        }
                    });
                }
            });

        egui::Panel::bottom("output")
            .resizable(true)
            .default_size(190.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("ВЫВОД");
                    if ui.button("Очистить").clicked() {
                        self.output.clear();
                        self.error = None;
                    }
                });
                ui.separator();
                if let Some((path, line, column, message)) = &self.error {
                    ui.colored_label(
                        Color32::LIGHT_RED,
                        format!("{}:{}:{}: {message}", path.display(), line, column),
                    );
                }
                if let Some(prompt) = self.input_prompt.clone() {
                    ui.horizontal(|ui| {
                        ui.label(prompt);
                        let response = ui.text_edit_singleline(&mut self.input_buffer);
                        let submit = ui.button("Отправить").clicked()
                            || (response.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter)));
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
            });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                for index in 0..self.documents.len() {
                    let dirty = self.documents[index].is_dirty();
                    let name = self.documents[index]
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy();
                    let text = format!("{}{}", name, if dirty { " ●" } else { "" });
                    if ui.selectable_label(self.active == index, text).clicked() {
                        self.active = index;
                    }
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
                    ctx.set_visuals(if self.light_theme {
                        egui::Visuals::light()
                    } else {
                        egui::Visuals::dark()
                    });
                }
            });
            ui.horizontal(|ui| {
                ui.label("Найти");
                ui.text_edit_singleline(&mut self.search_text);
                ui.label("Заменить на");
                ui.text_edit_singleline(&mut self.replace_text);
                if ui.button("Заменить всё").clicked() {
                    self.replace_all();
                }
            });
            ui.separator();
            let font_size = self.font_size;
            if let Some(doc) = self.document_mut() {
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            let line_height = font_size * 1.35;
                            let line_count = doc.text.lines().count().max(1);
                            ui.vertical(|ui| {
                                for line in 1..=line_count {
                                    ui.add_sized(
                                        [36.0, line_height],
                                        egui::Label::new(
                                            egui::RichText::new(line.to_string())
                                                .monospace()
                                                .size(font_size - 1.0)
                                                .color(Color32::from_rgb(100, 110, 125)),
                                        )
                                        .truncate(),
                                    );
                                }
                            });
                            let mut layouter =
                                |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap_width: f32| {
                                    let mut job = highlight(text.as_str(), font_size);
                                    job.wrap.max_width = wrap_width;
                                    ui.fonts_mut(|fonts| fonts.layout_job(job))
                                };
                            ui.add(
                                egui::TextEdit::multiline(&mut doc.text)
                                    .font(FontId::monospace(font_size))
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(line_count.max(20))
                                    .code_editor()
                                    .layouter(&mut layouter),
                            );
                        });
                    });
            } else {
                ui.centered_and_justified(|ui| ui.label("Откройте папку проекта или файл .hryk"));
            }
        });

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
        if self.running {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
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
            .map_err(|error| error.to_string());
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
            path.display(),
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
            path.display(),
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
        .map_err(|error| error.to_string())
}

fn collect_files(root: &Path, directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut entries = entries.filter_map(Result::ok).collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        {
            continue;
        }
        if path.is_dir() {
            collect_files(root, &path, files);
        } else if path.starts_with(root) {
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
        if path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'))
            || !path.starts_with(root)
        {
            continue;
        }
        let is_dir = path.is_dir();
        entries.push((path.clone(), depth, is_dir));
        if is_dir {
            collect_entries(root, &path, depth + 1, entries);
        }
    }
}

fn parse_location(message: &str) -> (usize, usize) {
    let mut pieces = message.rsplitn(3, ':');
    let _message = pieces.next();
    let column = pieces
        .next()
        .and_then(|part| part.parse().ok())
        .unwrap_or(1);
    let line = pieces
        .next()
        .and_then(|part| part.rsplit(':').next())
        .and_then(|part| part.parse().ok())
        .unwrap_or(1);
    (line, column)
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
            parse_location("E:\\work\\main.hryk:12:7: неизвестное имя"),
            (12, 7)
        );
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
}
