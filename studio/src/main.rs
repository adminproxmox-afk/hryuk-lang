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
        .or_else(|| saved_setting("workspace").map(PathBuf::from))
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
    let window_width = saved_setting("window_width")
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(1280.0)
        .clamp(800.0, 3840.0);
    let window_height = saved_setting("window_height")
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(820.0)
        .clamp(520.0, 2160.0);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([window_width, window_height])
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

fn saved_setting(key: &str) -> Option<String> {
    fs::read_to_string(settings_path())
        .ok()?
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name == key).then(|| value.to_owned())
        })
}

fn configure_theme(ctx: &egui::Context, light: bool) {
    let theme = ctx.theme();
    let mut style = ctx.style_of(theme).as_ref().clone();
    style.spacing.item_spacing = egui::vec2(7.0, 5.0);
    style.spacing.button_padding = egui::vec2(9.0, 5.0);
    style.spacing.interact_size = egui::vec2(30.0, 26.0);
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(11.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, FontId::proportional(17.0));

    let mut visuals = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    let (panel, editor, text, muted, line, selection) = if light {
        (
            Color32::from_rgb(247, 248, 250),
            Color32::from_rgb(253, 253, 254),
            Color32::from_rgb(39, 43, 51),
            Color32::from_rgb(112, 120, 132),
            Color32::from_rgb(231, 234, 239),
            Color32::from_rgb(205, 224, 246),
        )
    } else {
        (
            Color32::from_rgb(37, 37, 38),
            Color32::from_rgb(30, 30, 30),
            Color32::from_rgb(212, 212, 212),
            Color32::from_rgb(133, 133, 133),
            Color32::from_rgb(60, 60, 60),
            Color32::from_rgb(38, 79, 120),
        )
    };
    let accent = Color32::from_rgb(0, 122, 204);
    visuals.override_text_color = Some(text);
    visuals.weak_text_color = Some(muted);
    visuals.selection.bg_fill = selection;
    visuals.selection.stroke.color = Color32::from_rgb(190, 220, 255);
    visuals.widgets.inactive.bg_fill = if light {
        Color32::from_rgb(239, 242, 246)
    } else {
        Color32::from_rgb(38, 42, 49)
    };
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke.color = line;
    visuals.widgets.hovered.bg_fill = if light {
        Color32::from_rgb(229, 236, 245)
    } else {
        Color32::from_rgb(49, 55, 65)
    };
    visuals.widgets.hovered.bg_stroke.color = accent;
    visuals.widgets.active.bg_fill = if light {
        Color32::from_rgb(214, 230, 247)
    } else {
        Color32::from_rgb(39, 76, 112)
    };
    visuals.widgets.active.bg_stroke.color = line;
    visuals.widgets.open.bg_fill = if light {
        Color32::from_rgb(235, 240, 247)
    } else {
        Color32::from_rgb(36, 40, 47)
    };
    visuals.panel_fill = panel;
    visuals.window_fill = panel;
    visuals.extreme_bg_color = editor;
    visuals.text_edit_bg_color = Some(editor);
    visuals.code_bg_color = if light {
        Color32::from_rgb(239, 242, 246)
    } else {
        Color32::from_rgb(34, 38, 45)
    };
    visuals.window_stroke.color = line;
    visuals.hyperlink_color = accent;
    style.visuals = visuals;
    ctx.set_style_of(theme, style);
    ctx.request_repaint();
}

fn file_kind_icon(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("hryk") => "H",
        Some("rs") => "R",
        Some("toml") => "T",
        Some("md") => "M",
        Some("json") => "J",
        Some("hbc") => "B",
        _ => "-",
    }
}

fn activity_button(
    ui: &mut egui::Ui,
    activity: Activity,
    selected: bool,
    label: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(42.0, 42.0), egui::Sense::click());
    let visuals = ui.visuals();
    if selected {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(4.0, 2.0)),
            5.0,
            visuals.widgets.active.bg_fill,
        );
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.left_top(), egui::vec2(2.0, rect.height())),
            1.0,
            Color32::from_rgb(0, 122, 204),
        );
    } else if response.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(4.0, 2.0)),
            5.0,
            visuals.widgets.hovered.bg_fill,
        );
    }
    let color = if selected {
        Color32::from_rgb(0, 122, 204)
    } else {
        visuals.text_color()
    };
    let stroke = egui::Stroke::new(1.7, color);
    let center = rect.center();
    let painter = ui.painter();
    match activity {
        Activity::Explorer => {
            let folder = egui::Rect::from_center_size(center, egui::vec2(19.0, 15.0));
            painter.rect_stroke(folder, 2.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [folder.left_top(), egui::pos2(center.x - 3.0, folder.top())],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x - 3.0, folder.top()),
                    egui::pos2(center.x, folder.top() + 3.0),
                ],
                stroke,
            );
        }
        Activity::Search => {
            painter.circle_stroke(center - egui::vec2(2.0, 2.0), 6.5, stroke);
            painter.line_segment(
                [center + egui::vec2(3.0, 3.0), center + egui::vec2(9.0, 9.0)],
                stroke,
            );
        }
        Activity::SourceControl => {
            let top = center - egui::vec2(5.0, 8.0);
            let bottom = center - egui::vec2(5.0, -8.0);
            let branch = center + egui::vec2(5.0, 0.0);
            painter.line_segment([top, bottom], stroke);
            painter.line_segment([top, branch], stroke);
            for point in [top, bottom, branch] {
                painter.circle_filled(point, 2.6, color);
            }
        }
        Activity::Extensions => {
            for (x, y) in [(-5.0, -5.0), (5.0, -5.0), (-5.0, 5.0), (5.0, 5.0)] {
                painter.rect_stroke(
                    egui::Rect::from_center_size(center + egui::vec2(x, y), egui::vec2(7.0, 7.0)),
                    1.5,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        Activity::RunDebug => {
            let points = vec![
                center + egui::vec2(-5.0, -8.0),
                center + egui::vec2(8.0, 0.0),
                center + egui::vec2(-5.0, 8.0),
            ];
            painter.add(egui::Shape::closed_line(points.clone(), stroke));
            painter.add(egui::Shape::convex_polygon(
                points,
                color,
                egui::Stroke::NONE,
            ));
        }
        Activity::Project => {
            let box_rect = egui::Rect::from_center_size(center, egui::vec2(17.0, 16.0));
            painter.rect_stroke(box_rect, 2.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment([box_rect.left_top(), box_rect.right_top()], stroke);
            painter.circle_filled(center - egui::vec2(4.0, 2.0), 1.6, color);
            painter.circle_filled(center, 1.6, color);
            painter.circle_filled(center + egui::vec2(4.0, 2.0), 1.6, color);
        }
        Activity::Settings => {
            painter.circle_stroke(center, 7.0, stroke);
            painter.circle_filled(center, 2.2, color);
            for angle in [0.0_f32, 45.0, 90.0, 135.0] {
                let direction = egui::vec2(angle.to_radians().cos(), angle.to_radians().sin());
                painter.line_segment(
                    [center - direction * 10.0, center - direction * 7.0],
                    stroke,
                );
                painter.line_segment(
                    [center + direction * 7.0, center + direction * 10.0],
                    stroke,
                );
            }
        }
    }
    response.on_hover_text(label)
}

fn reveal_in_file_manager(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let mut command = std::process::Command::new("explorer.exe");
        if path.is_file() {
            command.arg("/select,").arg(path);
        } else {
            command.arg(path);
        }
        let _ = command.spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let target = if path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        let _ = std::process::Command::new("open").arg(target).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
}

struct Document {
    path: PathBuf,
    text: String,
    saved_text: String,
    revision: u64,
    pinned: bool,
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
            pinned: false,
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
    file_scan_tx: Sender<FileScanMessage>,
    file_scan_rx: Receiver<FileScanMessage>,
    file_scan_generation: u64,
    file_scanning: bool,
    collapsed_directories: HashSet<PathBuf>,
    active: usize,
    selected: Option<PathBuf>,
    output: String,
    history: Vec<RunRecord>,
    status: String,
    path_input: String,
    create_dialog: Option<CreateDialog>,
    rename_input: String,
    search_text: String,
    replace_text: String,
    search_open: bool,
    replace_open: bool,
    case_sensitive: bool,
    whole_word: bool,
    goto_open: bool,
    goto_line_input: String,
    save_as_open: bool,
    save_as_path_input: String,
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
    pending_selection: usize,
    show_delete_confirmation: bool,
    pending_navigation: Option<Navigation>,
    editor_cache: EditorLayoutCache,
    editor_cursor: usize,
    editor_cursor_line: usize,
    editor_cursor_path: Option<PathBuf>,
    activity: Activity,
    rename_dialog: bool,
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
    terminal_history: Vec<String>,
    terminal_history_index: usize,
    terminal_running: bool,
    terminal_tx: Sender<TerminalMessage>,
    terminal_rx: Receiver<TerminalMessage>,
    sidebar_visible: bool,
    bottom_visible: bool,
    editor_cursor_column: usize,
    last_action: Option<Action>,
    settings_path: PathBuf,
    focus_search: bool,
    zen_mode: bool,
    full_screen: bool,
    window_size: [f32; 2],
    show_hidden: bool,
    wrap_lines: bool,
    auto_indent: bool,
    auto_close_pairs: bool,
    line_numbers: bool,
    current_line_highlight: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Activity {
    Explorer,
    Search,
    SourceControl,
    Extensions,
    RunDebug,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum CreateKind {
    File,
    Folder,
}

struct CreateDialog {
    kind: CreateKind,
    parent: PathBuf,
    name: String,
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

struct FileScanMessage {
    generation: u64,
    root: PathBuf,
    entries: Vec<(PathBuf, usize, bool)>,
}

#[derive(Default)]
struct EditorLayoutCache {
    path: Option<PathBuf>,
    revision: u64,
    font_size: u32,
    light_theme: bool,
    job: Option<LayoutJob>,
}

struct RunRecord {
    label: String,
    output: String,
    error: Option<String>,
}

#[derive(Clone)]
enum Navigation {
    OpenRoot(PathBuf),
    CloseTab(usize),
    CloseOthers(usize),
    CloseAll,
}

impl Studio {
    fn set_theme(&mut self, ctx: &egui::Context, light: bool) {
        self.light_theme = light;
        self.editor_cache.job = None;
        configure_theme(ctx, light);
    }

    fn new(
        _cc: &eframe::CreationContext<'_>,
        root: PathBuf,
        initial_file: Option<PathBuf>,
    ) -> Self {
        let (worker_tx, worker_rx) = mpsc::channel();
        let (_prompt_tx, prompt_rx) = mpsc::channel();
        let (_stream_tx, stream_rx) = mpsc::channel();
        let (terminal_tx, terminal_rx) = mpsc::channel();
        let (file_scan_tx, file_scan_rx) = mpsc::channel();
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
            file_scan_tx,
            file_scan_rx,
            file_scan_generation: 0,
            file_scanning: false,
            collapsed_directories: HashSet::new(),
            active: 0,
            selected: None,
            output: String::new(),
            history: Vec::new(),
            status: "Готово".into(),
            path_input: String::new(),
            create_dialog: None,
            rename_input: String::new(),
            search_text: String::new(),
            replace_text: String::new(),
            search_open: false,
            replace_open: false,
            case_sensitive: false,
            whole_word: false,
            goto_open: false,
            goto_line_input: String::new(),
            save_as_open: false,
            save_as_path_input: String::new(),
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
            pending_selection: 0,
            show_delete_confirmation: false,
            pending_navigation: None,
            editor_cache: EditorLayoutCache::default(),
            editor_cursor: 0,
            editor_cursor_line: 0,
            editor_cursor_path: None,
            activity: Activity::Explorer,
            rename_dialog: false,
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
            terminal_history: Vec::new(),
            terminal_history_index: 0,
            terminal_running: false,
            terminal_tx,
            terminal_rx,
            sidebar_visible: preference("sidebar_visible") != Some("false"),
            bottom_visible: preference("bottom_visible") != Some("false"),
            editor_cursor_column: 1,
            last_action: None,
            settings_path,
            focus_search: false,
            zen_mode: false,
            full_screen: false,
            window_size: [
                preference("window_width")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(1280.0),
                preference("window_height")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(820.0),
            ],
            show_hidden: preference("show_hidden") == Some("true"),
            wrap_lines: preference("wrap_lines") != Some("false"),
            auto_indent: preference("auto_indent") != Some("false"),
            auto_close_pairs: preference("auto_close_pairs") != Some("false"),
            line_numbers: preference("line_numbers") != Some("false"),
            current_line_highlight: preference("current_line_highlight") != Some("false"),
        };
        configure_theme(&_cc.egui_ctx, app.light_theme);
        app.request_file_scan();
        if let Some(file) = initial_file {
            app.open_file(file);
        } else {
            for index in 0..64 {
                let Some(path) = preference(&format!("open_file_{index}")) else {
                    break;
                };
                let path = PathBuf::from(path);
                if path.starts_with(&app.root) && path.is_file() {
                    app.open_file_now(path);
                    if preference(&format!("pinned_file_{index}")) == Some("true")
                        && let Some(document) = app.documents.last_mut()
                    {
                        document.pinned = true;
                    }
                }
            }
            if let Some(active_path) = preference("active_file") {
                let active_path = PathBuf::from(active_path);
                if let Some(index) = app.documents.iter().position(|doc| doc.path == active_path) {
                    app.active = index;
                }
            }
        }
        app
    }

    fn document(&self) -> Option<&Document> {
        self.documents.get(self.active)
    }

    fn document_mut(&mut self) -> Option<&mut Document> {
        self.documents.get_mut(self.active)
    }

    fn request_file_scan(&mut self) {
        self.file_scan_generation = self.file_scan_generation.wrapping_add(1);
        let generation = self.file_scan_generation;
        let root = self.root.clone();
        let tx = self.file_scan_tx.clone();
        self.file_scanning = true;
        thread::spawn(move || {
            let mut entries = Vec::new();
            collect_entries(&root, &root, 0, &mut entries);
            let _ = tx.send(FileScanMessage {
                generation,
                root,
                entries,
            });
        });
    }

    fn poll_file_scan(&mut self) {
        while let Ok(result) = self.file_scan_rx.try_recv() {
            if result.generation == self.file_scan_generation && result.root == self.root {
                self.file_entries = Arc::new(result.entries);
                self.collapsed_directories
                    .retain(|path| path.starts_with(&self.root));
                self.file_scanning = false;
            }
        }
    }

    fn search_project(&mut self) {
        self.project_search_results.clear();
        let query = self.project_search.clone();
        let case_sensitive = self.case_sensitive;
        let whole_word = self.whole_word;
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
                if !find_matches(line, &query, case_sensitive, whole_word).is_empty() {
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
        self.terminal_history.push(command.clone());
        if self.terminal_history.len() > 200 {
            self.terminal_history.remove(0);
        }
        self.terminal_history_index = self.terminal_history.len();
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
        self.open_file_now(path);
    }

    fn open_file_now(&mut self, path: PathBuf) {
        if let Some(index) = self.documents.iter().position(|doc| doc.path == path) {
            self.active = index;
            self.selected = Some(path);
            return;
        }
        match Document::load(path) {
            Ok(doc) => {
                self.selected = Some(doc.path.clone());
                self.documents.push(doc);
                self.active = self.documents.len() - 1;
                self.status = "Файл открыт".into();
            }
            Err(error) => self.status = error,
        }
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

    fn save_all(&mut self) {
        let mut saved = 0;
        for document in &mut self.documents {
            if !document.is_dirty() {
                continue;
            }
            match fs::write(&document.path, &document.text) {
                Ok(()) => {
                    document.saved_text.clone_from(&document.text);
                    saved += 1;
                }
                Err(error) => {
                    self.status =
                        format!("Не удалось сохранить {}: {error}", document.path.display());
                    return;
                }
            }
        }
        self.status = format!("Сохранено файлов: {saved}");
    }

    fn save_as(&mut self) {
        let input = self.save_as_path_input.trim().to_owned();
        if input.is_empty() {
            self.status = "Введите путь для сохранения".into();
            return;
        }
        let Some(document) = self.document() else {
            self.status = "Нет открытого файла".into();
            return;
        };
        let source = document.text.clone();
        let current_path = document.path.clone();
        let active = self.active;
        let root = self.root.clone();
        let mut path = PathBuf::from(input);
        if !path.is_absolute() {
            path = root.join(path);
        }
        if path.extension().is_none() {
            path.set_extension("hryk");
        }
        if let Some(parent) = path.parent()
            && !parent.is_dir()
        {
            self.status = "Папка для сохранения не существует".into();
            return;
        }
        if path.exists() && path != current_path {
            self.status = format!("Файл уже существует: {}", path.display());
            return;
        }
        match fs::write(&path, &source) {
            Ok(()) => {
                if let Some(document) = self.documents.get_mut(active) {
                    document.path = path.clone();
                    document.saved_text.clone_from(&document.text);
                }
                self.selected = Some(path.clone());
                self.request_file_scan();
                self.save_as_open = false;
                self.save_as_path_input.clear();
                self.status = format!("Сохранено как: {}", path.display());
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
            Navigation::OpenRoot(path) => {
                self.root = path;
                self.documents.clear();
                self.active = 0;
                self.selected = None;
                self.collapsed_directories.clear();
                self.request_file_scan();
                self.status = format!("Проект открыт: {}", self.root.display());
            }
            Navigation::CloseTab(index) => self.close_tab_now(index),
            Navigation::CloseOthers(index) => self.close_other_tabs_now(index),
            Navigation::CloseAll => self.close_all_tabs_now(),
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

    fn begin_create(&mut self, kind: CreateKind) {
        let parent = self
            .selected
            .as_ref()
            .filter(|path| path.is_dir())
            .cloned()
            .or_else(|| {
                self.selected
                    .as_ref()
                    .and_then(|path| path.parent())
                    .map(Path::to_path_buf)
            })
            .unwrap_or_else(|| self.root.clone());
        self.create_dialog = Some(CreateDialog {
            kind,
            parent,
            name: String::new(),
        });
    }

    fn create_item(&mut self) {
        let Some(dialog) = self.create_dialog.take() else {
            return;
        };
        let name = dialog.name.trim();
        if name.is_empty() || Path::new(name).components().count() != 1 {
            self.status = "Введите имя без пути".into();
            self.create_dialog = Some(dialog);
            return;
        }
        let mut path = dialog.parent.join(name);
        if dialog.kind == CreateKind::File && path.extension().is_none() {
            path.set_extension("hryk");
        }
        let result = match dialog.kind {
            CreateKind::File => fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map(|_| ()),
            CreateKind::Folder => fs::create_dir(&path),
        };
        match result {
            Ok(()) => {
                self.selected = Some(path.clone());
                self.request_file_scan();
                if dialog.kind == CreateKind::File {
                    self.open_file(path);
                } else {
                    self.status = "Папка создана".into();
                }
            }
            Err(error) => {
                self.status = format!("Не удалось создать элемент: {error}");
                self.create_dialog = Some(dialog);
            }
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
                    }
                }
                self.selected = Some(target);
                self.request_file_scan();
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
                self.request_file_scan();
                self.status = "Удалено".into();
            }
            Err(error) => self.status = format!("Не удалось удалить: {error}"),
        }
    }

    fn replace_all(&mut self) {
        if self.search_text.is_empty() {
            self.status = "Введите текст для поиска".into();
            return;
        }
        let search = self.search_text.clone();
        let replacement = self.replace_text.clone();
        let case_sensitive = self.case_sensitive;
        let whole_word = self.whole_word;
        if let Some(doc) = self.document_mut() {
            let matches = find_matches(&doc.text, &search, case_sensitive, whole_word);
            for range in matches.iter().rev() {
                doc.text.replace_range(range.clone(), &replacement);
            }
            let count = matches.len();
            if count > 0 {
                doc.revision = doc.revision.wrapping_add(1);
            }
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
        let matches = find_matches(
            &doc.text,
            &self.search_text,
            self.case_sensitive,
            self.whole_word,
        );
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
                .find(|range| range.start < cursor_byte)
                .map(|range| range.start)
                .unwrap_or(matches.last().unwrap().start)
        } else {
            matches
                .iter()
                .find(|range| range.start > cursor_byte)
                .map(|range| range.start)
                .unwrap_or(matches[0].start)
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
        let selection_length = matches
            .iter()
            .find(|range| range.start == target)
            .map(|range| doc.text[range.clone()].chars().count())
            .unwrap_or(0);
        let path = doc.path.clone();
        self.pending_goto = Some((path, line, column));
        self.pending_selection = selection_length;
    }

    fn replace_current(&mut self) {
        let Some(doc) = self.document() else {
            return;
        };
        let matches = find_matches(
            &doc.text,
            &self.search_text,
            self.case_sensitive,
            self.whole_word,
        );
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
        let range = matches
            .iter()
            .find(|range| range.start >= cursor_byte)
            .or_else(|| matches.first())
            .unwrap()
            .clone();
        let path = doc.path.clone();
        let before = doc.text[..range.start].to_owned();
        let line = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let column = before
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .chars()
            .count()
            + 1;
        let replacement = self.replace_text.clone();
        let replacement_length = replacement.chars().count();
        if let Some(doc) = self.document_mut() {
            doc.text.replace_range(range, &replacement);
            doc.revision = doc.revision.wrapping_add(1);
        }
        self.pending_goto = Some((path, line, column));
        self.pending_selection = replacement_length;
        self.status = "Совпадение заменено".into();
    }

    fn close_tab(&mut self, index: usize) {
        if index >= self.documents.len() {
            return;
        }
        if self.documents[index].pinned {
            self.status = "Открепите вкладку перед закрытием".into();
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

    fn close_other_tabs(&mut self, keep: usize) {
        if self
            .documents
            .iter()
            .enumerate()
            .any(|(index, document)| index != keep && !document.pinned && document.is_dirty())
        {
            self.pending_navigation = Some(Navigation::CloseOthers(keep));
            return;
        }
        self.close_other_tabs_now(keep);
    }

    fn close_other_tabs_now(&mut self, keep: usize) {
        if keep >= self.documents.len() {
            return;
        }
        let selected_path = self.documents[keep].path.clone();
        self.documents
            .retain(|document| document.pinned || document.path == selected_path);
        self.active = self
            .documents
            .iter()
            .position(|document| document.path == selected_path)
            .unwrap_or(0);
    }

    fn close_all_tabs(&mut self) {
        if self
            .documents
            .iter()
            .any(|document| !document.pinned && document.is_dirty())
        {
            self.pending_navigation = Some(Navigation::CloseAll);
            return;
        }
        self.close_all_tabs_now();
    }

    fn close_all_tabs_now(&mut self) {
        self.documents.retain(|document| document.pinned);
        self.active = self.active.min(self.documents.len().saturating_sub(1));
    }

    fn open_document_at(&mut self, path: PathBuf, line: usize, column: usize) {
        self.open_file(path.clone());
        self.pending_goto = Some((path, line, column));
        self.pending_selection = 0;
    }

    fn show_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        match self.activity {
            Activity::Explorer => {
                ui.horizontal(|ui| {
                    ui.heading("Проводник");
                    if ui
                        .small_button("+Файл")
                        .on_hover_text("Новый файл")
                        .clicked()
                    {
                        self.begin_create(CreateKind::File);
                    }
                    if ui
                        .small_button("+Папка")
                        .on_hover_text("Новая папка")
                        .clicked()
                    {
                        self.begin_create(CreateKind::Folder);
                    }
                    if ui
                        .small_button("Обновить")
                        .on_hover_text("Обновить дерево")
                        .clicked()
                    {
                        self.request_file_scan();
                    }
                    if ui
                        .small_button("Свернуть")
                        .on_hover_text("Свернуть все папки")
                        .clicked()
                    {
                        self.collapsed_directories = self
                            .file_entries
                            .iter()
                            .filter(|(_, _, is_dir)| *is_dir)
                            .map(|(path, _, _)| path.clone())
                            .collect();
                    }
                });
                ui.small(
                    egui::RichText::new(
                        self.root.file_name().unwrap_or_default().to_string_lossy(),
                    )
                    .color(ui.visuals().weak_text_color()),
                );
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let entries = Arc::clone(&self.file_entries);
                    for (path, depth, is_dir) in entries.iter() {
                        if !self.show_hidden && path_has_hidden_component(path, &self.root) {
                            continue;
                        }
                        if has_collapsed_parent(path, &self.root, &self.collapsed_directories) {
                            continue;
                        }
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        let icon = if *is_dir {
                            if self.collapsed_directories.contains(path) {
                                ">"
                            } else {
                                "v"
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
                            }
                        }
                        if response.double_clicked() {
                            if !*is_dir && path.extension().is_none_or(|ext| ext != "hbc") {
                                self.open_file(path.clone());
                            }
                        }
                        response.context_menu(|ui| {
                            if *is_dir {
                                if ui.button("Новый файл…").clicked() {
                                    self.selected = Some(path.clone());
                                    self.begin_create(CreateKind::File);
                                    ui.close();
                                }
                                if ui.button("Новая папка…").clicked() {
                                    self.selected = Some(path.clone());
                                    self.begin_create(CreateKind::Folder);
                                    ui.close();
                                }
                            } else if ui.button("Открыть").clicked() {
                                if path.extension().is_none_or(|ext| ext != "hbc") {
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
                                self.rename_dialog = true;
                                ui.close();
                            }
                            if ui.button("Копировать путь").clicked() {
                                ui.ctx().copy_text(path.display().to_string());
                                self.status = "Путь скопирован".into();
                                ui.close();
                            }
                            if ui.button("Удалить…").clicked() {
                                self.selected = Some(path.clone());
                                self.show_delete_confirmation = true;
                                ui.close();
                            }
                            if ui.button("Показать в проводнике").clicked() {
                                reveal_in_file_manager(path);
                                ui.close();
                            }
                        });
                    }
                });
            }
            Activity::Search => {
                ui.heading("Поиск в проекте");
                ui.add_space(8.0);
                let query = ui.text_edit_singleline(&mut self.project_search);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.case_sensitive, "Aa");
                    ui.checkbox(&mut self.whole_word, "Целое слово");
                });
                if ui.button("Найти · Enter").clicked()
                    || (query.has_focus()
                        && ui.ctx().input(|input| input.key_pressed(egui::Key::Enter)))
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
            Activity::SourceControl => {
                ui.heading("Управление версиями");
                ui.separator();
                ui.label("Git-интеграция ещё не подключена.");
                ui.small("Этот раздел зарезервирован для изменений, веток и истории коммитов.");
                if ui.button("Открыть папку проекта").clicked() {
                    reveal_in_file_manager(&self.root);
                }
            }
            Activity::Extensions => {
                ui.heading("Пакеты и модули");
                ui.small("Исходники HRYUK в проекте");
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
            Activity::RunDebug => {
                ui.heading("Запуск и сборка");
                ui.separator();
                ui.label(if self.running {
                    "Выполняется…"
                } else {
                    "Готово к запуску"
                });
                if ui
                    .add_enabled(!self.running, egui::Button::new("▶ Запустить · F5"))
                    .clicked()
                {
                    self.start_worker(Action::Run);
                }
                if ui
                    .add_enabled(!self.running, egui::Button::new("Проверить файл"))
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
                if self.running
                    && ui.button("Остановить · Shift+F5").clicked()
                    && let Some(cancel) = &self.cancel
                {
                    cancel.store(true, Ordering::Relaxed);
                }
                ui.separator();
                ui.small("Исходный отладчик пока не реализован.");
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
                    self.set_theme(ui.ctx(), false);
                }
                if ui
                    .selectable_label(self.light_theme, "Светлая тема")
                    .clicked()
                {
                    self.set_theme(ui.ctx(), true);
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
                ui.separator();
                ui.label("Редактор");
                ui.checkbox(&mut self.wrap_lines, "Перенос строк");
                ui.checkbox(&mut self.line_numbers, "Номера строк");
                ui.checkbox(&mut self.current_line_highlight, "Подсветка текущей строки");
                ui.checkbox(&mut self.auto_indent, "Автоотступы");
                ui.checkbox(&mut self.auto_close_pairs, "Закрывать скобки и кавычки");
                ui.checkbox(&mut self.show_hidden, "Показывать скрытые файлы");
                ui.separator();
                ui.label("Рабочее пространство");
                ui.checkbox(&mut self.sidebar_visible, "Боковая панель");
                ui.checkbox(&mut self.bottom_visible, "Нижняя панель");
                if ui.button("Режим Zen").clicked() {
                    self.zen_mode = !self.zen_mode;
                }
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
                    let history_up = input.has_focus()
                        && ui.input(|state| state.key_pressed(egui::Key::ArrowUp));
                    let history_down = input.has_focus()
                        && ui.input(|state| state.key_pressed(egui::Key::ArrowDown));
                    if history_up && !self.terminal_history.is_empty() {
                        self.terminal_history_index = self.terminal_history_index.saturating_sub(1);
                        self.terminal_command =
                            self.terminal_history[self.terminal_history_index].clone();
                    } else if history_down {
                        self.terminal_history_index =
                            (self.terminal_history_index + 1).min(self.terminal_history.len());
                        self.terminal_command = self
                            .terminal_history
                            .get(self.terminal_history_index)
                            .cloned()
                            .unwrap_or_default();
                    }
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
            "workspace={}\nwindow_width={}\nwindow_height={}\nfont_size={}\nlight_theme={}\nsidebar_width={}\nbottom_height={}\ntab_width={}\nsidebar_visible={}\nbottom_visible={}\nshow_hidden={}\nwrap_lines={}\nauto_indent={}\nauto_close_pairs={}\nline_numbers={}\ncurrent_line_highlight={}\nactive_file={}\n",
            self.root.display(),
            self.window_size[0],
            self.window_size[1],
            self.font_size,
            self.light_theme,
            self.sidebar_width,
            self.bottom_height,
            self.tab_width,
            self.sidebar_visible,
            self.bottom_visible,
            self.show_hidden,
            self.wrap_lines,
            self.auto_indent,
            self.auto_close_pairs,
            self.line_numbers,
            self.current_line_highlight,
            self.document()
                .map(|document| document.path.display().to_string())
                .unwrap_or_default(),
        );
        let mut preferences = preferences;
        for (index, document) in self.documents.iter().enumerate() {
            preferences.push_str(&format!("open_file_{index}={}\n", document.path.display()));
            preferences.push_str(&format!("pinned_file_{index}={}\n", document.pinned));
        }
        let _ = fs::write(&self.settings_path, preferences);
    }
}

impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(size) = ctx.input(|input| input.viewport().inner_rect.map(|rect| rect.size())) {
            self.window_size = [size.x, size.y];
        }
        self.poll_worker();
        self.poll_terminal();
        self.poll_file_scan();
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.palette_open = false;
            self.quick_open = false;
            self.search_open = false;
            self.goto_open = false;
            if self.zen_mode {
                self.zen_mode = false;
            }
        }
        if ctx.input(|i| {
            i.key_pressed(egui::Key::S)
                && (i.modifiers.command || i.modifiers.ctrl)
                && i.modifiers.shift
        }) {
            self.save_as_open = true;
            self.save_as_path_input = self
                .document()
                .map(|document| document.path.display().to_string())
                .unwrap_or_default();
        } else if ctx.input(|i| {
            i.key_pressed(egui::Key::S)
                && (i.modifiers.command || i.modifiers.ctrl)
                && !i.modifiers.shift
        }) {
            self.save_active();
        }
        if ctx.input(|i| {
            i.key_pressed(egui::Key::O)
                && (i.modifiers.command || i.modifiers.ctrl)
                && i.modifiers.shift
        }) {
            self.activity = Activity::Project;
            self.sidebar_visible = true;
        } else if ctx.input(|i| {
            i.key_pressed(egui::Key::O)
                && (i.modifiers.command || i.modifiers.ctrl)
                && !i.modifiers.shift
        }) {
            self.quick_open = true;
            self.palette_query.clear();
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
            self.search_open = true;
            self.focus_search = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::H) && (i.modifiers.command || i.modifiers.ctrl)) {
            self.search_open = true;
            self.replace_open = true;
            self.focus_search = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::G) && (i.modifiers.command || i.modifiers.ctrl)) {
            self.goto_open = true;
            self.goto_line_input.clear();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::N) && (i.modifiers.command || i.modifiers.ctrl)) {
            self.begin_create(CreateKind::File);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::B) && (i.modifiers.command || i.modifiers.ctrl)) {
            self.sidebar_visible = !self.sidebar_visible;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::J) && (i.modifiers.command || i.modifiers.ctrl)) {
            self.bottom_visible = !self.bottom_visible;
        }
        if ctx.input(|i| {
            i.key_pressed(egui::Key::Backtick) && (i.modifiers.command || i.modifiers.ctrl)
        }) {
            self.bottom_visible = true;
            self.bottom_tab = BottomTab::Terminal;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Tab) && (i.modifiers.command || i.modifiers.ctrl))
            && self.documents.len() > 1
        {
            self.active = if ctx.input(|i| i.modifiers.shift) {
                self.active
                    .checked_sub(1)
                    .unwrap_or(self.documents.len() - 1)
            } else {
                (self.active + 1) % self.documents.len()
            };
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F5) && !i.modifiers.shift) {
            self.start_worker(Action::Run);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F5) && i.modifiers.shift)
            && let Some(cancel) = &self.cancel
        {
            cancel.store(true, Ordering::Relaxed);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::W) && (i.modifiers.command || i.modifiers.ctrl))
            && !self.documents.is_empty()
        {
            self.close_tab(self.active);
        }

        if !self.zen_mode {
            egui::Panel::top("main-menu").show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("H")
                            .strong()
                            .color(Color32::from_rgb(0, 122, 204)),
                    );
                    ui.label(egui::RichText::new("RYUK").strong());
                    ui.menu_button("Файл", |ui| {
                        if ui.button("Новый файл…  Ctrl+N").clicked() {
                            self.begin_create(CreateKind::File);
                            ui.close();
                        }
                        if ui.button("Открыть файл…  Ctrl+O").clicked() {
                            self.quick_open = true;
                            self.palette_query.clear();
                            ui.close();
                        }
                        if ui.button("Открыть папку проекта…  Ctrl+Shift+O").clicked()
                        {
                            self.activity = Activity::Project;
                            self.sidebar_visible = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Сохранить  Ctrl+S").clicked() {
                            self.save_active();
                            ui.close();
                        }
                        if ui.button("Сохранить всё").clicked() {
                            self.save_all();
                            ui.close();
                        }
                        if ui.button("Сохранить как…  Ctrl+Shift+S").clicked() {
                            self.save_as_open = true;
                            self.save_as_path_input = self
                                .document()
                                .map(|document| document.path.display().to_string())
                                .unwrap_or_default();
                            ui.close();
                        }
                        if ui.button("Закрыть вкладку  Ctrl+W").clicked()
                            && !self.documents.is_empty()
                        {
                            self.close_tab(self.active);
                            ui.close();
                        }
                    });
                    ui.menu_button("Правка", |ui| {
                        if ui.button("Поиск в файле  Ctrl+F").clicked() {
                            self.search_open = true;
                            self.replace_open = false;
                            self.focus_search = true;
                            ui.close();
                        }
                        if ui.button("Заменить в файле  Ctrl+H").clicked() {
                            self.search_open = true;
                            self.replace_open = true;
                            self.focus_search = true;
                            ui.close();
                        }
                        if ui.button("Поиск по проекту  Ctrl+Shift+F").clicked() {
                            self.activity = Activity::Search;
                            self.sidebar_visible = true;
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
                        if ui.button("Режим Zen").clicked() {
                            self.zen_mode = !self.zen_mode;
                            ui.close();
                        }
                        if ui.button("Полный экран").clicked() {
                            self.full_screen = !self.full_screen;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(
                                self.full_screen,
                            ));
                            ui.close();
                        }
                    });
                    ui.menu_button("Переход", |ui| {
                        if ui.button("Быстрое открытие  Ctrl+P").clicked() {
                            self.quick_open = true;
                            self.palette_query.clear();
                            ui.close();
                        }
                        if ui.button("Перейти к строке…  Ctrl+G").clicked() {
                            self.goto_open = true;
                            self.goto_line_input.clear();
                            ui.close();
                        }
                    });
                    ui.menu_button("Запуск", |ui| {
                        if ui.button("Запустить файл  F5").clicked() {
                            self.start_worker(Action::Run);
                            ui.close();
                        }
                        if ui.button("Остановить  Shift+F5").clicked() {
                            if let Some(cancel) = &self.cancel {
                                cancel.store(true, Ordering::Relaxed);
                            }
                            ui.close();
                        }
                    });
                    ui.menu_button("Сборка", |ui| {
                        if ui.button("Проверить файл").clicked() {
                            self.start_worker(Action::Check);
                            ui.close();
                        }
                        if ui.button("Скомпилировать .hbc").clicked() {
                            self.start_worker(Action::Compile);
                            ui.close();
                        }
                        if ui.button("Запустить .hbc").clicked() {
                            self.start_worker(Action::RunBytecode);
                            ui.close();
                        }
                    });
                    ui.menu_button("Терминал", |ui| {
                        if ui.button("Показать консоль команд проекта").clicked()
                        {
                            self.bottom_visible = true;
                            self.bottom_tab = BottomTab::Terminal;
                            ui.close();
                        }
                        if ui.button("Очистить консоль").clicked() {
                            self.terminal_output.clear();
                            ui.close();
                        }
                    });
                    ui.menu_button("Справка", |ui| {
                        ui.label("HRYUK Studio · Среда разработки HRYUK");
                        ui.label("Системный терминал доступен через отдельное приложение.");
                    });
                    ui.separator();
                    if ui
                        .button("Сохранить")
                        .on_hover_text("Сохранить файл · Ctrl+S")
                        .clicked()
                    {
                        self.save_active();
                    }
                    if ui
                        .add_enabled(!self.running, egui::Button::new("▶ Запуск"))
                        .on_hover_text("Запустить файл · F5")
                        .clicked()
                    {
                        self.start_worker(Action::Run);
                    }
                    if ui
                        .add_enabled(!self.running, egui::Button::new("✓ Проверить"))
                        .on_hover_text("Проверить текущий файл")
                        .clicked()
                    {
                        self.start_worker(Action::Check);
                    }
                    if ui
                        .add_enabled(!self.running, egui::Button::new("Сборка"))
                        .on_hover_text("Собрать байткод .hbc")
                        .clicked()
                    {
                        self.start_worker(Action::Compile);
                    }
                    if ui
                        .add_enabled(!self.running, egui::Button::new(".hbc"))
                        .on_hover_text("Запустить байткод")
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
        }
        if self.sidebar_visible && !self.zen_mode {
            let sidebar = egui::Panel::left("workspace-sidebar")
                .resizable(true)
                .default_size(self.sidebar_width)
                .min_size(180.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            for (activity, label) in [
                                (Activity::Explorer, "Проводник"),
                                (Activity::Search, "Поиск"),
                                (Activity::SourceControl, "Управление версиями"),
                                (Activity::Extensions, "Пакеты и модули"),
                                (Activity::RunDebug, "Запуск и сборка"),
                                (Activity::Project, "Проект"),
                                (Activity::Settings, "Настройки"),
                            ] {
                                if activity_button(ui, activity, self.activity == activity, label)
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

        if !self.zen_mode {
            egui::Panel::bottom("status-bar").show(ui, |ui| {
                ui.horizontal(|ui| {
                    let document_path = self.documents.get(self.active).map(|doc| &doc.path);
                    ui.colored_label(Color32::from_rgb(0, 122, 204), "HRYUK");
                    if self.error.is_some() {
                        if ui
                            .colored_label(Color32::from_rgb(236, 104, 104), "● 1")
                            .on_hover_text("Открыть ошибку")
                            .clicked()
                        {
                            self.bottom_visible = true;
                            self.bottom_tab = BottomTab::Problems;
                        }
                    } else {
                        ui.colored_label(Color32::from_rgb(137, 196, 142), "● 0");
                    }
                    if let Some(path) = document_path {
                        ui.separator();
                        ui.label(path.file_name().unwrap_or_default().to_string_lossy())
                            .on_hover_text(path.display().to_string());
                    }
                    ui.separator();
                    ui.label(format!(
                        "Строка {}, столбец {}",
                        self.editor_cursor_line + 1,
                        self.editor_cursor_column
                    ));
                    ui.separator();
                    ui.label(format!("{} пробела", self.tab_width));
                    ui.separator();
                    ui.label("UTF-8");
                    ui.separator();
                    let language = document_path
                        .and_then(|path| path.extension())
                        .and_then(|extension| extension.to_str())
                        .map(|extension| match extension {
                            "hryk" => "HRYUK",
                            "rs" => "Rust",
                            "toml" => "TOML",
                            "md" => "Markdown",
                            "json" => "JSON",
                            _ => "Текст",
                        })
                        .unwrap_or("Без файла");
                    ui.label(language);
                    ui.separator();
                    ui.label(format!("HRYUK {}", env!("CARGO_PKG_VERSION")));
                    ui.separator();
                    ui.label(if self.running {
                        "Выполняется…"
                    } else {
                        &self.status
                    });
                    if ui
                        .small_button("Панель ×")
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
        }

        egui::CentralPanel::default().show(ui, |ui| {
            if !self.zen_mode {
                ui.horizontal_wrapped(|ui| {
                    let mut close_tab = None;
                    let mut close_others = None;
                    let mut close_all = false;
                    for index in 0..self.documents.len() {
                        let dirty = self.documents[index].is_dirty();
                        let path = self.documents[index].path.clone();
                        let pinned = self.documents[index].pinned;
                        let name = self.documents[index]
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy();
                        let text = format!(
                            "{} {}{}{}",
                            file_kind_icon(&path),
                            name,
                            if pinned { " [P]" } else { "" },
                            if dirty { " ●" } else { "" }
                        );
                        ui.group(|ui| {
                            ui.horizontal(|ui| {
                                let tab = ui.selectable_label(self.active == index, text);
                                if tab.clicked() {
                                    self.active = index;
                                }
                                if !pinned && ui.small_button("×").clicked() {
                                    close_tab = Some(index);
                                }
                                tab.on_hover_text(path.display().to_string())
                                    .context_menu(|ui| {
                                    if ui
                                        .button(if pinned { "Открепить вкладку" } else { "Закрепить вкладку" })
                                        .clicked()
                                    {
                                        self.documents[index].pinned = !pinned;
                                        ui.close();
                                    }
                                    if ui.button("Копировать путь").clicked() {
                                        ui.ctx().copy_text(path.display().to_string());
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui
                                        .add_enabled(!pinned, egui::Button::new("Закрыть вкладку"))
                                        .clicked()
                                    {
                                        close_tab = Some(index);
                                        ui.close();
                                    }
                                    if ui.button("Закрыть другие вкладки").clicked() {
                                        close_others = Some(index);
                                        ui.close();
                                    }
                                    if ui.button("Закрыть все незакреплённые").clicked() {
                                        close_all = true;
                                        ui.close();
                                    }
                                    });
                            });
                        });
                    }
                    if let Some(index) = close_tab {
                        self.close_tab(index);
                    }
                    if let Some(index) = close_others {
                        self.close_other_tabs(index);
                    }
                    if close_all {
                        self.close_all_tabs();
                    }
                    ui.separator();
                    if ui.small_button("A−").clicked() {
                        self.font_size = (self.font_size - 1.0).max(10.0);
                    }
                    if ui.small_button("A+").clicked() {
                        self.font_size = (self.font_size + 1.0).min(30.0);
                    }
                    if ui
                        .small_button("Найти")
                        .on_hover_text("Поиск в файле · Ctrl+F")
                        .clicked()
                    {
                        self.search_open = true;
                        self.replace_open = false;
                        self.focus_search = true;
                    }
                    if ui
                        .small_button(if self.light_theme {
                            "Тёмная тема"
                        } else {
                            "Светлая тема"
                        })
                        .clicked()
                    {
                        self.set_theme(&ctx, !self.light_theme);
                    }
                });
            }
            if self.search_open {
                let mut close_search = false;
                let mut next = false;
                let mut previous = false;
                egui::Frame::new()
                    .fill(if self.light_theme {
                        Color32::from_rgb(247, 248, 250)
                    } else {
                        Color32::from_rgb(37, 37, 38)
                    })
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Найти");
                            let mut search_field =
                                egui::TextEdit::singleline(&mut self.search_text)
                                    .id_salt("editor-search")
                                    .hint_text("Текст для поиска")
                                    .desired_width(220.0);
                            if self.focus_search {
                                search_field = search_field.cursor_at_end(true);
                            }
                            let search = ui.add(search_field);
                            if self.focus_search {
                                search.request_focus();
                                self.focus_search = false;
                            }
                            next = ui.button("След. ↓").clicked()
                                || (search.has_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter)));
                            previous = ui.button("Пред. ↑").clicked();
                            if ui
                                .selectable_label(self.case_sensitive, "Aa")
                                .on_hover_text("Учитывать регистр")
                                .clicked()
                            {
                                self.case_sensitive = !self.case_sensitive;
                            }
                            if ui
                                .selectable_label(self.whole_word, "Слово")
                                .on_hover_text("Только целые слова")
                                .clicked()
                            {
                                self.whole_word = !self.whole_word;
                            }
                            if self.replace_open {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.replace_text)
                                        .hint_text("Замена")
                                        .desired_width(170.0),
                                );
                                if ui.button("Заменить").clicked() {
                                    self.replace_current();
                                }
                                if ui.button("Заменить всё").clicked() {
                                    self.replace_all();
                                }
                            }
                            if ui
                                .small_button("×")
                                .on_hover_text("Закрыть поиск")
                                .clicked()
                            {
                                close_search = true;
                            }
                        });
                    });
                if next {
                    self.search_in_active(false);
                } else if previous {
                    self.search_in_active(true);
                }
                if close_search {
                    self.search_open = false;
                    self.replace_open = false;
                }
            }
            let font_size = self.font_size;
            let tab_width = self.tab_width;
            let light_theme = self.light_theme;
            let wrap_lines = self.wrap_lines;
            let auto_indent = self.auto_indent;
            let auto_close_pairs = self.auto_close_pairs;
            let line_numbers = self.line_numbers;
            let current_line_highlight = self.current_line_highlight;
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
                    .hscroll(!wrap_lines)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            let font_id = FontId::monospace(font_size);
                            let line_height = ui.fonts_mut(|fonts| fonts.row_height(&font_id))
                                + ui.spacing().extra_text_line_spacing;
                            let line_count = doc.text.lines().count().max(1);
                            let (gutter, _) = ui.allocate_exact_size(
                                egui::vec2(
                                    if line_numbers { 44.0 } else { 0.0 },
                                    line_count as f32 * line_height,
                                ),
                                egui::Sense::hover(),
                            );
                            let painter = ui.painter_at(gutter);
                            painter.rect_filled(
                                gutter,
                                0.0,
                                if self.light_theme {
                                    Color32::from_rgb(242, 244, 247)
                                } else {
                                    Color32::from_rgb(37, 37, 38)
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
                            if current_line_highlight && (first..last).contains(&cursor_line) {
                                let top = gutter.top() + cursor_line as f32 * line_height;
                                painter.rect_filled(
                                    egui::Rect::from_min_size(
                                        egui::pos2(gutter.left(), top),
                                        egui::vec2(gutter.width(), line_height),
                                    ),
                                    0.0,
                                    if self.light_theme {
                                        Color32::from_rgb(219, 232, 247)
                                    } else {
                                        Color32::from_rgb(45, 45, 48)
                                    },
                                );
                            }
                            if line_numbers {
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
                            }
                            let mut layouter =
                                |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap_width: f32| {
                                    if editor_cache.path.as_deref() != Some(document_path.as_path())
                                        || editor_cache.revision != revision
                                        || editor_cache.font_size != font_size.to_bits()
                                        || editor_cache.light_theme != light_theme
                                        || editor_cache.job.is_none()
                                    {
                                        editor_cache.job =
                                            Some(highlight(text.as_str(), font_size, light_theme));
                                        editor_cache.path = Some(document_path.clone());
                                        editor_cache.revision = revision;
                                        editor_cache.font_size = font_size.to_bits();
                                        editor_cache.light_theme = light_theme;
                                    }
                                    let mut job = editor_cache.job.as_ref().unwrap().clone();
                                    job.wrap.max_width = wrap_width;
                                    ui.fonts_mut(|fonts| fonts.layout_job(job))
                                };
                            let mut editor = egui::TextEdit::multiline(&mut doc.text)
                                .id_salt(("hryuk-source-editor", doc.path.clone()))
                                .font(font_id)
                                .desired_width(if wrap_lines {
                                    ui.available_width().max(160.0)
                                } else {
                                    f32::INFINITY
                                })
                                .min_size(ui.available_size())
                                .desired_rows(line_count.max(1))
                                .code_editor()
                                .frame(
                                    egui::Frame::new()
                                        .fill(if light_theme {
                                            Color32::from_rgb(253, 253, 254)
                                        } else {
                                            Color32::from_rgb(30, 30, 30)
                                        })
                                        .stroke(egui::Stroke::NONE),
                                )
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
                                            auto_close_pairs
                                                .then(|| text.chars().next().and_then(pair_for))
                                                .flatten()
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
                                    } else if auto_indent
                                        && enter_pressed
                                        && text_char_at(&doc.text, index.saturating_sub(1))
                                            == Some('\n')
                                    {
                                        let indentation =
                                            indentation_after_newline(&doc.text, index, tab_width);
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
                                    let selection_end =
                                        char_index.saturating_add(self.pending_selection);
                                    editor.state.cursor.set_char_range(Some(
                                        egui::text::CCursorRange::two(
                                            egui::text::CCursor::new(char_index),
                                            egui::text::CCursor::new(selection_end),
                                        ),
                                    ));
                                    editor.state.store(&ctx, editor.response.id);
                                    editor.response.request_focus();
                                    self.pending_selection = 0;
                                } else {
                                    keep_goto = Some((path, line, column));
                                }
                            }
                        });
                    });
            } else {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.heading(
                            egui::RichText::new("HRYUK Studio")
                                .size(26.0)
                                .strong(),
                        );
                        ui.add_space(6.0);
                        ui.label("Среда разработки HRYUK");
                        ui.add_space(18.0);
                        ui.monospace(self.root.display().to_string());
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button("Открыть папку проекта").clicked() {
                                self.activity = Activity::Project;
                                self.sidebar_visible = true;
                            }
                            if ui.button("Создать файл .hryk").clicked() {
                                self.begin_create(CreateKind::File);
                            }
                            if ui.button("Быстро открыть · Ctrl+P").clicked() {
                                self.quick_open = true;
                                self.palette_query.clear();
                            }
                        });
                        ui.add_space(12.0);
                        ui.weak("Переключайтесь между вкладками через Ctrl+Tab · Откройте командную палитру через Ctrl+Shift+P");
                    });
                });
            }
            if self.pending_goto.is_none() {
                self.pending_goto = keep_goto;
            }
        });

        if self.palette_open {
            let mut selected_command = None;
            let mut first_command = None;
            let mut run_first = false;
            egui::Window::new("Командная палитра")
                .id(egui::Id::NULL.with("command-palette"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
                .show(&ctx, |ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.palette_query)
                            .id_salt("command-palette-input")
                            .hint_text("Введите команду…")
                            .desired_width(430.0),
                    );
                    response.request_focus();
                    run_first = response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.separator();
                    let query = self.palette_query.to_lowercase();
                    let commands = [
                        ("HRYUK: Run File", 0),
                        ("HRYUK: Check File", 1),
                        ("HRYUK: Compile to .hbc", 2),
                        ("HRYUK: Run Bytecode", 3),
                        ("File: Save All", 4),
                        ("File: New File", 5),
                        ("Editor: Find", 6),
                        ("Editor: Replace", 7),
                        ("Editor: Go to Line", 8),
                        ("View: Toggle Sidebar", 9),
                        ("View: Toggle Panel", 10),
                        ("View: Zen Mode", 11),
                        ("Terminal: Show Command Runner", 12),
                        ("Terminal: Clear", 13),
                        ("View: Show Explorer", 14),
                        ("Search: Search in Project", 15),
                        ("Preferences: Open Settings", 16),
                        ("View: Toggle Theme", 17),
                        ("View: Toggle Full Screen", 18),
                        ("File: New Folder", 19),
                        ("File: Save As", 20),
                        ("File: Open Folder", 21),
                        ("View: Source Control", 22),
                    ];
                    egui::ScrollArea::vertical()
                        .max_height(420.0)
                        .show(ui, |ui| {
                            for (name, action) in commands {
                                if name.to_lowercase().contains(&query) {
                                    if first_command.is_none() {
                                        first_command = Some(action);
                                    }
                                    if ui.selectable_label(false, name).clicked() {
                                        selected_command = Some(action);
                                    }
                                }
                            }
                        });
                });
            if run_first && selected_command.is_none() {
                selected_command = first_command;
            }
            if let Some(action) = selected_command {
                match action {
                    0 => self.start_worker(Action::Run),
                    1 => self.start_worker(Action::Check),
                    2 => self.start_worker(Action::Compile),
                    3 => self.start_worker(Action::RunBytecode),
                    4 => self.save_all(),
                    5 => self.begin_create(CreateKind::File),
                    6 => {
                        self.search_open = true;
                        self.replace_open = false;
                        self.focus_search = true;
                    }
                    7 => {
                        self.search_open = true;
                        self.replace_open = true;
                        self.focus_search = true;
                    }
                    8 => {
                        self.goto_open = true;
                        self.goto_line_input.clear();
                    }
                    9 => self.sidebar_visible = !self.sidebar_visible,
                    10 => self.bottom_visible = !self.bottom_visible,
                    11 => self.zen_mode = !self.zen_mode,
                    12 => {
                        self.bottom_visible = true;
                        self.bottom_tab = BottomTab::Terminal;
                    }
                    13 => self.terminal_output.clear(),
                    14 => {
                        self.activity = Activity::Explorer;
                        self.sidebar_visible = true;
                    }
                    15 => {
                        self.activity = Activity::Search;
                        self.sidebar_visible = true;
                    }
                    16 => {
                        self.activity = Activity::Settings;
                        self.sidebar_visible = true;
                    }
                    17 => self.set_theme(&ctx, !self.light_theme),
                    18 => {
                        self.full_screen = !self.full_screen;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.full_screen));
                    }
                    19 => self.begin_create(CreateKind::Folder),
                    20 => {
                        self.save_as_open = true;
                        self.save_as_path_input = self
                            .document()
                            .map(|document| document.path.display().to_string())
                            .unwrap_or_default();
                    }
                    21 => {
                        self.activity = Activity::Project;
                        self.sidebar_visible = true;
                    }
                    22 => {
                        self.activity = Activity::SourceControl;
                        self.sidebar_visible = true;
                    }
                    _ => {}
                }
                self.palette_open = false;
            } else if run_first {
                self.palette_open = false;
            }
        }
        if self.quick_open {
            let mut quick_open_path = None;
            let mut first_matching_path = None;
            egui::Window::new("Быстрое открытие")
                .id(egui::Id::unique("quick-open"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
                .show(&ctx, |ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.palette_query)
                            .id_salt("quick-open-input")
                            .hint_text("Имя файла проекта…")
                            .desired_width(430.0),
                    );
                    response.request_focus();
                    let submit = response.has_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let query = self.palette_query.to_lowercase();
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            for (path, _, is_dir) in self.file_entries.iter() {
                                if !is_dir
                                    && path.extension().is_none_or(|extension| extension != "hbc")
                                    && (self.show_hidden
                                        || !path_has_hidden_component(path, &self.root))
                                {
                                    let label = path
                                        .strip_prefix(&self.root)
                                        .unwrap_or(path)
                                        .display()
                                        .to_string();
                                    if label.to_lowercase().contains(&query) {
                                        if first_matching_path.is_none() {
                                            first_matching_path = Some(path.clone());
                                        }
                                        if ui.selectable_label(false, &label).clicked() {
                                            quick_open_path = Some(path.clone());
                                            self.quick_open = false;
                                        }
                                    }
                                }
                            }
                        });
                    if submit {
                        quick_open_path = first_matching_path.clone();
                        self.quick_open = false;
                    }
                });
            if let Some(path) = quick_open_path {
                self.open_file(path);
            }
        }

        if self.create_dialog.is_some() {
            let mut create = false;
            let mut cancel = false;
            egui::Window::new("Создать элемент")
                .id(egui::Id::NULL.with("create-project-item"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(&ctx, |ui| {
                    if let Some(dialog) = &mut self.create_dialog {
                        ui.label(match dialog.kind {
                            CreateKind::File => "Новый файл",
                            CreateKind::Folder => "Новая папка",
                        });
                        ui.small(dialog.parent.display().to_string());
                        let input = ui.add(
                            egui::TextEdit::singleline(&mut dialog.name)
                                .hint_text("Имя")
                                .desired_width(300.0),
                        );
                        input.request_focus();
                        ui.horizontal(|ui| {
                            create = ui.button("Создать").clicked()
                                || (input.has_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter)));
                            cancel = ui.button("Отмена").clicked();
                        });
                    }
                });
            if create {
                self.create_item();
            } else if cancel {
                self.create_dialog = None;
            }
        }

        if self.rename_dialog {
            let mut rename = false;
            let mut cancel = false;
            egui::Window::new("Переименовать")
                .id(egui::Id::NULL.with("rename-project-item"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(&ctx, |ui| {
                    if let Some(path) = &self.selected {
                        ui.small(path.display().to_string());
                    }
                    let input = ui.add(
                        egui::TextEdit::singleline(&mut self.rename_input).desired_width(300.0),
                    );
                    input.request_focus();
                    ui.horizontal(|ui| {
                        rename = ui.button("Переименовать").clicked()
                            || (input.has_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter)));
                        cancel = ui.button("Отмена").clicked();
                    });
                });
            if rename {
                self.rename_selected();
                self.rename_dialog = false;
            } else if cancel {
                self.rename_dialog = false;
            }
        }

        if self.goto_open {
            let mut goto = false;
            let mut cancel = false;
            egui::Window::new("Перейти к строке")
                .id(egui::Id::NULL.with("goto-line"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
                .show(&ctx, |ui| {
                    ui.label("Номер строки");
                    let input = ui.add(
                        egui::TextEdit::singleline(&mut self.goto_line_input)
                            .hint_text("Например: 42")
                            .desired_width(320.0),
                    );
                    input.request_focus();
                    ui.horizontal(|ui| {
                        goto = ui.button("Перейти").clicked()
                            || (input.has_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter)));
                        cancel = ui.button("Отмена").clicked();
                    });
                });
            if goto {
                if let Ok(line) = self.goto_line_input.parse::<usize>() {
                    if let Some(doc) = self.document() {
                        self.pending_goto = Some((doc.path.clone(), line.max(1), 1));
                        self.pending_selection = 0;
                    }
                }
                self.goto_open = false;
            } else if cancel {
                self.goto_open = false;
            }
        }

        if self.save_as_open {
            let mut save = false;
            let mut cancel = false;
            egui::Window::new("Сохранить файл как")
                .id(egui::Id::NULL.with("save-as-file"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(&ctx, |ui| {
                    ui.label("Путь относительно проекта или абсолютный путь");
                    let input = ui.add(
                        egui::TextEdit::singleline(&mut self.save_as_path_input)
                            .desired_width(380.0),
                    );
                    input.request_focus();
                    ui.horizontal(|ui| {
                        save = ui.button("Сохранить").clicked()
                            || (input.has_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter)));
                        cancel = ui.button("Отмена").clicked();
                    });
                });
            if save {
                self.save_as();
            } else if cancel {
                self.save_as_open = false;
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

fn path_has_hidden_component(path: &Path, root: &Path) -> bool {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .any(|component| component.as_os_str().to_string_lossy().starts_with('.'))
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

fn indentation_after_newline(text: &str, cursor: usize, tab_width: usize) -> String {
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
        format!("{existing}{}", " ".repeat(tab_width))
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

fn find_matches(
    text: &str,
    query: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> Vec<std::ops::Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let mut folded = String::new();
    let mut original_start = Vec::new();
    let mut original_end = Vec::new();
    if !case_sensitive {
        for (start, character) in text.char_indices() {
            let end = start + character.len_utf8();
            for folded_character in character.to_lowercase() {
                let mut encoded = [0; 4];
                let bytes = folded_character.encode_utf8(&mut encoded).as_bytes();
                folded.push(folded_character);
                for _ in bytes {
                    original_start.push(start);
                    original_end.push(end);
                }
            }
        }
    }
    let query_folded = query.to_lowercase();
    let needle = if case_sensitive { query } else { &query_folded };
    let haystack = if case_sensitive { text } else { &folded };
    let mut result = Vec::new();
    for (match_start, _) in haystack.match_indices(needle) {
        let range = if case_sensitive {
            match_start..match_start + needle.len()
        } else {
            let match_end = match_start + needle.len();
            original_start[match_start]..original_end[match_end - 1]
        };
        let left_is_word = text[..range.start]
            .chars()
            .next_back()
            .is_some_and(|character| character.is_alphanumeric() || character == '_');
        let right_is_word = text[range.end..]
            .chars()
            .next()
            .is_some_and(|character| character.is_alphanumeric() || character == '_');
        if !whole_word || (!left_is_word && !right_is_word) {
            result.push(range);
        }
    }
    result
}

fn highlight(source: &str, font_size: f32, light_theme: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    let default = TextFormat {
        font_id: FontId::monospace(font_size),
        color: if light_theme {
            Color32::from_rgb(48, 54, 64)
        } else {
            Color32::from_rgb(216, 222, 233)
        },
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
            | hryuk::TokenKind::ProgramEnd => {
                if light_theme {
                    Color32::from_rgb(112, 65, 156)
                } else {
                    Color32::from_rgb(198, 160, 246)
                }
            }
            hryuk::TokenKind::String(_) => {
                if light_theme {
                    Color32::from_rgb(55, 112, 67)
                } else {
                    Color32::from_rgb(163, 190, 140)
                }
            }
            hryuk::TokenKind::Number(_)
            | hryuk::TokenKind::True
            | hryuk::TokenKind::False
            | hryuk::TokenKind::Null => {
                if light_theme {
                    Color32::from_rgb(171, 77, 48)
                } else {
                    Color32::from_rgb(208, 135, 112)
                }
            }
            hryuk::TokenKind::Identifier(_) => {
                if light_theme {
                    Color32::from_rgb(28, 105, 128)
                } else {
                    Color32::from_rgb(136, 192, 208)
                }
            }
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
    fn syntax_highlighting_uses_contrasting_palettes_for_both_themes() {
        let dark = highlight("ЧЕЛ amount = 42", 14.0, false);
        let light = highlight("ЧЕЛ amount = 42", 14.0, true);
        assert_eq!(dark.sections.len(), light.sections.len());
        assert!(
            dark.sections
                .iter()
                .zip(&light.sections)
                .any(|(dark, light)| dark.format.color != light.format.color)
        );
        assert_ne!(light.sections[0].format.color, Color32::WHITE);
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
            indentation_after_newline(block, block.chars().count(), 4),
            "    "
        );
        assert_eq!(
            indentation_after_newline(nested, nested.chars().count(), 4),
            "    "
        );
        assert_eq!(indentation_after_newline(end, end.chars().count(), 4), "");
    }
}
