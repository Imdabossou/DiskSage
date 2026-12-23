//! The window: start page, scan progress, and the five views of a finished scan.

use crate::actions::{self, Allowed};
use crate::advice::{self, Act, Level};
use crate::disks::{self, DiskInfo};
use crate::scan::{self, Progress, ScanResult};
use crate::theme::{self, badge, card, level_color, level_fill, palette};
use crate::tree::{self, Kind, Node, fmt_age, fmt_count, fmt_size};
use crate::treemap;
use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, Stroke};
use egui_extras::{Column, TableBuilder};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const APP: &str = "DiskSage";

pub fn run(args: Vec<OsString>) {
    let size = flag(&args, "--size")
        .and_then(|v| v.split_once('x'))
        .and_then(|(w, h)| Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?]))
        .unwrap_or([1280.0, 820.0]);
    let mut viewport =
        egui::ViewportBuilder::default().with_title(APP).with_app_id("disksage").with_inner_size(size).with_min_inner_size([860.0, 540.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/disksage.png")) {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };
    if let Err(e) = eframe::run_native(APP, options, Box::new(move |cc| Ok(Box::new(App::new(cc, &args))))) {
        eprintln!("DiskSage couldn't open its window: {e}\nUse `DiskSage --report <folder>` for a text report instead.");
    }
}

fn flag<'a>(args: &'a [OsString], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|a| a.to_str())
}

/// What was typed or pasted as a folder: allows quotes (Windows' "Copy as path" adds them), `~` and
/// a bare drive letter.
fn typed_path(text: &str) -> PathBuf {
    let t = text.trim().trim_matches('"');
    if let (Some(rest), Some(home)) = (t.strip_prefix('~'), home_dir())
        && (rest.is_empty() || rest.starts_with(std::path::is_separator))
    {
        return home.join(rest.trim_start_matches(std::path::is_separator));
    }
    disks::drive_root(PathBuf::from(t))
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Prefs {
    theme: String,
    all_drives: bool,
    /// Offers "Delete anyway" for items DiskSage would normally refuse.
    advanced: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Folders,
    Map,
    Suggestions,
    Files,
    Types,
}

struct Running {
    path: PathBuf,
    progress: Arc<Progress>,
    slot: Arc<Mutex<Option<ScanResult>>>,
    started: Instant,
    /// Bytes in use on the drive, when scanning a whole drive: gives a progress bar.
    expected: Option<u64>,
}

struct Confirm {
    path: Vec<u32>,
    act: Act,
    check: bool,
    checked: bool,
    /// Advanced mode: DiskSage would normally refuse this.
    forced: bool,
}

struct Trashing {
    slot: Arc<Mutex<Option<Vec<actions::Outcome>>>>,
    label: String,
}

struct Row {
    path: Vec<u32>,
    depth: usize,
}

pub struct App {
    prefs: Prefs,
    path_input: String,
    running: Option<Running>,
    result: Option<ScanResult>,
    tab: Tab,
    selected: Option<Vec<u32>>,
    map_root: Vec<u32>,
    rows: Vec<Row>,
    rows_dirty: bool,
    scroll_to_selected: bool,
    confirm: Option<Confirm>,
    trashing: Option<Trashing>,
    message: Option<(String, bool, Instant)>,
    disks: Vec<DiskInfo>,
    now: u64,
    last_accent: Option<Color32>,
    pending_select: Option<String>,
    /// `--all-drives` was given: applies to this run without changing the saved setting.
    all_drives_flag: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, args: &[OsString]) -> App {
        crate::system_accent::start(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx);
        let prefs: Prefs = cc.storage.and_then(|s| eframe::get_value(s, "prefs")).unwrap_or_default();
        let theme_name = flag(args, "--theme").map_or(prefs.theme.clone(), str::to_string);
        cc.egui_ctx.set_theme(match theme_name.as_str() {
            "light" => egui::ThemePreference::Light,
            "dark" => egui::ThemePreference::Dark,
            _ => egui::ThemePreference::System,
        });
        let mut app = App {
            prefs,
            path_input: home_dir().map(|p| p.display().to_string()).unwrap_or_default(),
            running: None,
            result: None,
            tab: match flag(args, "--tab") {
                Some("map") => Tab::Map,
                Some("suggestions") => Tab::Suggestions,
                Some("files") => Tab::Files,
                Some("types") => Tab::Types,
                _ => Tab::Folders,
            },
            selected: None,
            map_root: vec![],
            rows: vec![],
            rows_dirty: true,
            scroll_to_selected: false,
            confirm: None,
            trashing: None,
            message: None,
            disks: disks::list(),
            now: scan::now_secs(),
            last_accent: None,
            pending_select: flag(args, "--select").map(str::to_string),
            all_drives_flag: args.iter().any(|a| a == "--all-drives"),
        };
        if args.iter().any(|a| a == "--demo") {
            let r = crate::demo::build();
            app.path_input = r.root_path.display().to_string();
            app.result = Some(r);
            app.selected = Some(vec![]);
            if let Some(sel) = app.pending_select.take() {
                app.select_by_names(&sel);
            }
            return app;
        }
        // A folder given on the command line is scanned straight away.
        if let Some(p) = crate::folder_arg(args) {
            app.path_input = p.display().to_string();
            app.start_scan(p);
        }
        app
    }

    fn start_scan(&mut self, path: PathBuf) {
        if self.running.is_some() || self.trashing.is_some() {
            return;
        }
        let abs = std::path::absolute(&path).unwrap_or(path);
        if !abs.exists() {
            self.say(format!("{} doesn't exist.", abs.display()), true);
            return;
        }
        let expected = self.disks.iter().find(|d| d.mount == abs).map(|d| d.total.saturating_sub(d.free));
        let same_drive = disks::same_drive(&abs, &self.disks);
        let (progress, slot) = scan::start(abs.clone(), scan::Options { stay_on_drive: !self.all_drives(), same_drive });
        self.path_input = abs.display().to_string();
        self.running = Some(Running { path: abs, progress, slot, started: Instant::now(), expected });
    }

    fn all_drives(&self) -> bool {
        self.prefs.all_drives || self.all_drives_flag
    }

    fn say(&mut self, text: String, error: bool) {
        self.message = Some((text, error, Instant::now()));
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(run) = &self.running {
            let done = run.slot.lock().unwrap().take();
            match done {
                Some(r) => {
                    self.running = None;
                    if r.cancelled {
                        self.say("Scan stopped. The sizes shown only cover what was scanned so far.".into(), false);
                    }
                    self.selected = Some(vec![]);
                    self.map_root = vec![];
                    self.rows_dirty = true;
                    let mut r = r;
                    r.root.expanded = true;
                    self.result = Some(r);
                    self.now = scan::now_secs();
                    if let Some(sel) = self.pending_select.take() {
                        self.select_by_names(&sel);
                    }
                }
                None => ctx.request_repaint_after(Duration::from_millis(120)),
            }
        }
        if let Some(t) = &self.trashing {
            let done = t.slot.lock().unwrap().take();
            match done {
                Some(outcomes) => {
                    let label = self.trashing.take().unwrap().label;
                    self.finish_trash(outcomes, &label);
                }
                None => ctx.request_repaint_after(Duration::from_millis(120)),
            }
        }
    }

    fn finish_trash(&mut self, mut outcomes: Vec<actions::Outcome>, label: &str) {
        // Remove from the deepest and last index first so the other paths stay valid.
        outcomes.sort_by(|a, b| b.tree_path.cmp(&a.tree_path));
        let mut freed = 0;
        let mut failed = 0;
        let mut first_error = None;
        for o in &outcomes {
            match &o.error {
                None => freed += o.bytes,
                Some(e) => {
                    failed += 1;
                    first_error.get_or_insert_with(|| e.clone());
                }
            }
        }
        let bin = bin(self.result.as_ref());
        // The result is gone if the user went back to the start page meanwhile.
        if let Some(r) = &mut self.result {
            for o in outcomes.iter().filter(|o| o.error.is_none()) {
                tree::remove(&mut r.root, &o.tree_path);
                if let Some(sel) = &mut self.selected {
                    tree::adjust_after_remove(sel, &o.tree_path);
                }
                tree::adjust_after_remove(&mut self.map_root, &o.tree_path);
            }
            // The folders above are smaller now, so they may belong further down their lists.
            let selected = self.selected.as_ref().map(|sel| tree::names(&r.root, sel));
            let map_root = tree::names(&r.root, &self.map_root);
            // Everything moved in one go comes from the same folder.
            if let Some((_, parent)) = outcomes.first().and_then(|o| o.tree_path.split_last()) {
                tree::resort(&mut r.root, parent);
            }
            self.selected = selected.map(|names| tree::find(&r.root, &names));
            self.map_root = tree::find(&r.root, &map_root);
            scan::with_deep_stack(|| scan::analyse(r));
            self.rows_dirty = true;
        }
        let mut msg = if failed == 0 && !outcomes.is_empty() && outcomes.iter().all(|o| o.gone) {
            format!("{label} was already gone, so there was nothing to move.")
        } else if freed > 0 || failed == 0 {
            format!("Moved {} from {label} to the {bin}. Empty the {bin} to get the space back.", fmt_size(freed))
        } else {
            String::new()
        };
        if failed > 0 {
            if !msg.is_empty() {
                msg.push(' ');
            }
            msg.push_str(&format!(
                "{} item{} couldn't be moved (in use, protected, or too big for the bin): {}",
                failed,
                if failed == 1 { "" } else { "s" },
                first_error.unwrap_or_default()
            ));
        }
        self.say(msg, failed > 0 && freed == 0);
    }

    fn select_by_names(&mut self, names: &str) {
        let Some(r) = &mut self.result else { return };
        let mut path = vec![];
        let mut n = &mut r.root;
        for name in names.split('/').filter(|s| !s.is_empty()) {
            n.expanded = true;
            let Some(i) = n.children.iter().position(|c| &*c.name == name) else { break };
            path.push(i as u32);
            n = &mut n.children[i];
        }
        self.selected = Some(path);
        self.rows_dirty = true;
        self.scroll_to_selected = true;
    }

    /// Selects `path`, opening every folder above it, and shows it in the Folders view.
    fn reveal(&mut self, path: &[u32]) {
        if let Some(r) = &mut self.result {
            let mut n = &mut r.root;
            for &i in path {
                n.expanded = true;
                n = &mut n.children[i as usize];
            }
        }
        self.selected = Some(path.to_vec());
        self.rows_dirty = true;
        self.scroll_to_selected = true;
        self.tab = Tab::Folders;
    }

    fn rebuild_rows(&mut self) {
        self.rows.clear();
        if let Some(r) = &self.result {
            fn add(n: &Node, path: &mut Vec<u32>, depth: usize, rows: &mut Vec<Row>) {
                rows.push(Row { path: path.clone(), depth });
                if n.expanded {
                    for (i, c) in n.children.iter().enumerate() {
                        path.push(i as u32);
                        add(c, path, depth + 1, rows);
                        path.pop();
                    }
                }
            }
            add(&r.root, &mut vec![], 0, &mut self.rows);
        }
        self.rows_dirty = false;
    }

    fn ask_trash(&mut self, path: Vec<u32>) {
        // One at a time: the finished move renumbers the tree, which would point a second one at
        // the wrong items.
        if self.trashing.is_some() {
            return;
        }
        let Some(r) = &self.result else { return };
        let Some(node) = r.root.get(&path) else { return };
        if r.demo {
            self.say("This is the demo: none of these files exist, so nothing was deleted.".into(), false);
            return;
        }
        match actions::allowed(node, path.is_empty()) {
            Allowed::Yes { act, check } => self.confirm = Some(Confirm { path, act, check, checked: false, forced: false }),
            Allowed::No(_) if self.prefs.advanced => {
                if let Some(act) = actions::forced(node, path.is_empty()) {
                    self.confirm = Some(Confirm { path, act, check: true, checked: false, forced: true });
                }
            }
            Allowed::No(_) => {}
        }
    }

    fn do_trash(&mut self, c: &Confirm) {
        let Some(r) = &self.result else { return };
        let Some(node) = r.root.get(&c.path) else { return };
        let full = tree::full_path(&r.root_path, &r.root, &c.path);
        let items: Vec<(Vec<u32>, PathBuf, u64)> = match c.act {
            Act::Contents => node
                .children
                .iter()
                .enumerate()
                .map(|(i, ch)| {
                    let mut p = c.path.clone();
                    p.push(i as u32);
                    (p, full.join(&*ch.name), ch.size)
                })
                .collect(),
            _ => vec![(c.path.clone(), full, node.size)],
        };
        let label = format!("\u{201c}{}\u{201d}", short_name(&node.name));
        self.trashing = Some(Trashing { slot: actions::trash_items(items), label });
    }
}

fn bin(r: Option<&ScanResult>) -> &'static str {
    actions::bin_name(r.map_or_else(advice::current_os, |r| r.os))
}

fn short_name(name: &str) -> String {
    if name.chars().count() > 48 { name.chars().take(47).chain(['…']).collect() } else { name.to_string() }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// Draws `text`, showing `code` spans as monospace buttons that copy themselves.
fn rich_text(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, part) in text.split('`').enumerate() {
            if part.is_empty() {
                continue;
            }
            if i % 2 == 1 {
                let resp = ui.add(egui::Button::new(RichText::new(part).code()).frame(false)).on_hover_text("Click to copy");
                if resp.clicked() {
                    ui.ctx().copy_text(part.to_string());
                }
            } else {
                ui.label(part);
            }
        }
    });
}

/// A thin bar for "share of the parent".
fn share_bar(ui: &mut egui::Ui, frac: f32, color: Color32) {
    let p = palette(ui);
    let w = ui.available_width().min(110.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 10.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, p.track);
    let mut fill = rect;
    fill.set_width((rect.width() * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { 1.5 } else { 0.0 }));
    ui.painter().rect_filled(fill, 3.0, color);
}

/// The open/closed triangle in front of a folder. Returns true when clicked.
fn expander(ui: &mut egui::Ui, active: bool, open: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), if active { Sense::click() } else { Sense::hover() });
    if active {
        let c = if resp.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
        let m = rect.center();
        let pts = if open {
            vec![m + egui::vec2(-4.5, -2.5), m + egui::vec2(4.5, -2.5), m + egui::vec2(0.0, 3.5)]
        } else {
            vec![m + egui::vec2(-2.5, -4.5), m + egui::vec2(3.5, 0.0), m + egui::vec2(-2.5, 4.5)]
        };
        ui.painter().add(egui::Shape::convex_polygon(pts, c, Stroke::NONE));
    }
    resp.clicked()
}

/// A small drawn folder or file icon (the bundled fonts have no reliable symbols for these).
fn kind_icon(ui: &mut egui::Ui, kind: Kind, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
    let p = ui.painter();
    let stroke = Stroke::new(1.3, color);
    match kind {
        Kind::Dir | Kind::Unreadable => {
            let body = egui::Rect::from_min_max(rect.min + egui::vec2(1.5, 4.5), rect.max - egui::vec2(1.5, 2.5));
            let tab = egui::Rect::from_min_max(rect.min + egui::vec2(1.5, 2.5), rect.min + egui::vec2(7.5, 5.0));
            p.rect_filled(tab, 1.0, color);
            p.rect_stroke(body, 1.5, stroke, egui::StrokeKind::Inside);
            if kind == Kind::Unreadable {
                p.line_segment([body.left_top() + egui::vec2(3.0, 3.0), body.right_bottom() - egui::vec2(3.0, 3.0)], stroke);
            }
        }
        Kind::File => {
            let r = egui::Rect::from_min_max(rect.min + egui::vec2(3.5, 1.5), rect.max - egui::vec2(3.5, 1.5));
            let fold = 4.0;
            let pts =
                vec![r.left_top(), r.right_top() - egui::vec2(fold, 0.0), r.right_top() + egui::vec2(0.0, fold), r.right_bottom(), r.left_bottom()];
            p.add(egui::Shape::closed_line(pts, stroke));
        }
        Kind::Skipped => {
            let c = rect.center();
            p.line_segment([c + egui::vec2(-5.0, 3.0), c + egui::vec2(4.0, -3.0)], stroke);
            p.line_segment([c + egui::vec2(4.0, -3.0), c + egui::vec2(0.0, -3.5)], stroke);
            p.line_segment([c + egui::vec2(4.0, -3.0), c + egui::vec2(3.5, 1.0)], stroke);
        }
    }
}

fn right_label(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(text);
    });
}

// ------------------------------------------------------------------ frame

impl eframe::App for App {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "prefs", &self.prefs);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::refresh(&ctx, &mut self.last_accent);
        self.poll(&ctx);
        if self.rows_dirty {
            self.rebuild_rows();
        }

        let pal = palette(ui);
        let bar = egui::Frame::new().fill(pal.card).inner_margin(egui::Margin::symmetric(16, 10)).stroke(Stroke::new(1.0, pal.card_stroke));
        egui::Panel::top("top").frame(bar).show(ui, |ui| {
            self.top_bar(ui);
            if self.result.is_some() && self.running.is_none() {
                ui.add_space(6.0);
                self.tabs(ui);
            }
        });

        let status = egui::Frame::new().fill(pal.card).inner_margin(egui::Margin::symmetric(16, 6)).stroke(Stroke::new(1.0, pal.card_stroke));
        egui::Panel::bottom("status").frame(status).exact_size(30.0).show(ui, |ui| self.status_bar(ui));

        if self.result.is_some() && self.running.is_none() {
            let side = egui::Frame::new().fill(pal.bg).inner_margin(egui::Margin::symmetric(14, 14));
            egui::Panel::right("details").frame(side).resizable(true).default_size(360.0).size_range(280.0..=560.0).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.details(ui));
            });
        }

        let central = egui::Frame::new().fill(pal.bg).inner_margin(egui::Margin::symmetric(16, 12));
        egui::CentralPanel::default().frame(central).show(ui, |ui| {
            if let Some(run) = &self.running {
                scanning_view(ui, run);
            } else if self.result.is_none() {
                self.start_page(ui);
            } else {
                match self.tab {
                    Tab::Folders => self.folders(ui),
                    Tab::Map => self.map(ui),
                    Tab::Suggestions => self.suggestions(ui),
                    Tab::Files => self.largest_files(ui),
                    Tab::Types => self.types(ui),
                }
            }
        });

        self.confirm_dialog(&ctx);
        self.keyboard(&ctx);
        // What was just opened, closed or picked shows up in the next frame, so ask for one.
        if self.rows_dirty || self.scroll_to_selected {
            ctx.request_repaint();
        }
    }
}

impl App {
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let pal = palette(ui);
        ui.horizontal(|ui| {
            // The one bit of flair: the name.
            let mut job = egui::text::LayoutJob::default();
            job.append("Disk", 0.0, egui::TextFormat { font_id: egui::FontId::proportional(21.0), color: pal.text, ..Default::default() });
            job.append("Sage", 0.0, egui::TextFormat { font_id: egui::FontId::proportional(21.0), color: pal.accent, italics: true, ..Default::default() });
            if ui.add(egui::Label::new(job).sense(Sense::click())).on_hover_text("Back to the start page").clicked() && self.running.is_none() {
                self.result = None;
                self.disks = disks::list();
            }
            ui.add_space(12.0);
            let busy = self.running.is_some();
            let edit = ui.add_enabled(
                !busy,
                egui::TextEdit::singleline(&mut self.path_input).hint_text("Folder or drive to scan").desired_width((ui.available_width() - 330.0).max(200.0)),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.add_enabled(!busy, egui::Button::new("Choose…")).on_hover_text("Pick a folder to scan").clicked()
                && let Some(p) = rfd::FileDialog::new().set_directory(&self.path_input).pick_folder() {
                    self.path_input = p.display().to_string();
                    self.start_scan(p);
                }
            // Scan and Stop share one slot, so the button never moves under the pointer.
            let slot = egui::vec2(84.0, 28.0);
            if busy {
                if ui.add_sized(slot, egui::Button::new("Stop")).clicked()
                    && let Some(r) = &self.running {
                        r.progress.cancel.store(true, Ordering::Relaxed);
                    }
            } else {
                let label = if self.result.is_some() { "Rescan" } else { "Scan" };
                let go = ui.add_sized(slot, egui::Button::new(RichText::new(label).strong()).fill(pal.accent.gamma_multiply(0.30))).clicked();
                if go || enter {
                    let p = typed_path(&self.path_input);
                    self.start_scan(p);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("Settings", |ui| {
                    ui.label(RichText::new("Theme").strong());
                    let ctx = ui.ctx().clone();
                    let mut pref = ctx.options(|o| o.theme_preference);
                    let before = pref;
                    ui.radio_value(&mut pref, egui::ThemePreference::System, "Follow system");
                    ui.radio_value(&mut pref, egui::ThemePreference::Light, "Light");
                    ui.radio_value(&mut pref, egui::ThemePreference::Dark, "Dark");
                    if pref != before {
                        ctx.set_theme(pref);
                        self.prefs.theme = match pref {
                            egui::ThemePreference::Light => "light",
                            egui::ThemePreference::Dark => "dark",
                            egui::ThemePreference::System => "system",
                        }
                        .into();
                    }
                    ui.separator();
                    ui.checkbox(&mut self.prefs.all_drives, "Include other drives mounted inside")
                        .on_hover_text("Normally a scan stays on one drive, so a USB disk or network share inside the folder isn't counted as part of it. Takes effect on the next scan.");
                    ui.separator();
                    ui.checkbox(&mut self.prefs.advanced, "Advanced mode: let me delete anything")
                        .on_hover_text("Adds \u{201c}Delete anyway\u{201d} to items DiskSage would normally refuse, for when you know better. It still goes to the bin and still asks first. Links and other drives are never offered.");
                });
            });
        });
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let pal = palette(ui);
        let n_sugg = self.result.as_ref().map_or(0, |r| r.suggestions.len());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let sugg = format!("Suggestions ({n_sugg})");
            for (t, label) in [
                (Tab::Folders, "Folders"),
                (Tab::Map, "Map"),
                (Tab::Suggestions, sugg.as_str()),
                (Tab::Files, "Largest files"),
                (Tab::Types, "File types"),
            ] {
                let selected = self.tab == t;
                let text = RichText::new(label).size(15.0).color(if selected { pal.accent } else { pal.weak });
                let resp = ui.add(egui::Button::new(text).frame(false).min_size(egui::vec2(0.0, 28.0)));
                if selected {
                    let r = resp.rect;
                    ui.painter().line_segment(
                        [egui::pos2(r.left() + 4.0, r.bottom() + 1.0), egui::pos2(r.right() - 4.0, r.bottom() + 1.0)],
                        Stroke::new(2.5, pal.accent),
                    );
                }
                if resp.clicked() {
                    self.tab = t;
                }
                ui.add_space(10.0);
            }
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            if let Some(t) = &self.trashing {
                ui.spinner();
                ui.label(format!("Moving {} to the {}…", t.label, bin(self.result.as_ref())));
            } else if let Some((msg, err, at)) = &self.message {
                if let Some(left) = Duration::from_secs(20).checked_sub(at.elapsed()) {
                    ui.ctx().request_repaint_after(left);
                    let c = if *err { level_color(Level::Keep, ui.visuals().dark_mode) } else { ui.visuals().text_color() };
                    ui.add(egui::Label::new(RichText::new(msg).color(c)).truncate());
                } else {
                    self.message = None;
                }
            } else if let Some(r) = &self.result {
                if r.errors > 0
                    && cfg!(windows)
                    && !r.demo
                    && !crate::elevate::is_elevated()
                    && ui.small_button("Restart as administrator").on_hover_text("Measure the folders Windows only shows to administrators").clicked()
                {
                    match crate::elevate::relaunch(&r.root_path, self.all_drives()) {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => self.message = Some((e, true, Instant::now())),
                    }
                }
                ui.weak(format!(
                    "{} in {} files · {} {:.1} s{}",
                    fmt_size(r.root.size),
                    fmt_count(r.root.files),
                    if r.cancelled { "incomplete, stopped after" } else { "scanned in" },
                    r.elapsed.as_secs_f64(),
                    if r.errors > 0 { format!(" · {} folders couldn't be read", fmt_count(r.errors)) } else { String::new() }
                ));
            } else {
                ui.weak("Nothing is deleted without asking, and everything goes to the bin first.");
            }
        });
    }

    // -------------------------------------------------------------- start page

    fn start_page(&mut self, ui: &mut egui::Ui) {
        let mut scan_this = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(820.0);
            ui.add_space(8.0);
            ui.heading("What's filling your disk?");
            ui.label("Pick a drive or folder. DiskSage measures everything in it, then explains what the big things are and which ones are safe to clean up.");
            ui.add_space(12.0);
            let p = palette(ui);
            for d in &self.disks {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width(ui.available_width() - 110.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(d.mount.display().to_string()).strong().size(15.0));
                                if !d.name.is_empty() && d.name != d.mount.to_string_lossy() {
                                    ui.weak(&d.name);
                                }
                            });
                            let used = d.total.saturating_sub(d.free);
                            ui.weak(format!("{} used of {} · {} free{}", fmt_size(used), fmt_size(d.total), fmt_size(d.free), if d.removable { " · removable" } else { "" }));
                            let frac = used as f32 / d.total.max(1) as f32;
                            let color = if frac > 0.9 { level_color(Level::Keep, ui.visuals().dark_mode) } else { p.accent };
                            ui.add_space(2.0);
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(560.0), 8.0), Sense::hover());
                            ui.painter().rect_filled(rect, 4.0, p.track);
                            ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * frac, rect.height())), 4.0, color);
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add_sized([84.0, 28.0], egui::Button::new("Scan")).clicked() {
                                scan_this = Some(d.mount.clone());
                            }
                        });
                    });
                });
                ui.add_space(6.0);
            }
            if let Some(home) = home_dir() {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width(ui.available_width() - 110.0);
                            ui.label(RichText::new("Your home folder").strong().size(15.0));
                            ui.weak(format!("{}: your files, downloads and app data. Quicker than a whole drive.", home.display()));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add_sized([84.0, 28.0], egui::Button::new("Scan")).clicked() {
                                scan_this = Some(home.clone());
                            }
                        });
                    });
                });
            }
            ui.add_space(16.0);
            ui.label(RichText::new("What the colours mean").strong());
            ui.add_space(4.0);
            legend(ui);
            if cfg!(windows) {
                ui.add_space(12.0);
                ui.weak("Tip: some Windows folders can only be measured when DiskSage runs as administrator (right-click > Run as administrator).");
            }
        });
        if let Some(p) = scan_this {
            self.start_scan(p);
        }
    }

    // -------------------------------------------------------------- folders view

    fn folders(&mut self, ui: &mut egui::Ui) {
        let Some(r) = &self.result else { return };
        let pal = palette(ui);
        let selected = self.selected.clone();
        let scroll_row = if self.scroll_to_selected { selected.as_ref().and_then(|s| self.rows.iter().position(|row| &row.path == s)) } else { None };
        self.scroll_to_selected = false;
        let mut toggle = None;
        let mut select = None;
        let mut table = TableBuilder::new(ui)
            .id_salt("folders")
            .striped(true)
            .resizable(true)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::initial(380.0).at_least(200.0).clip(true))
            .column(Column::exact(58.0))
            .column(Column::initial(80.0))
            .column(Column::initial(150.0))
            .column(Column::initial(80.0))
            .column(Column::remainder().at_least(90.0));
        if let Some(i) = scroll_row {
            table = table.scroll_to_row(i, Some(Align::Center));
        }
        table
            .header(24.0, |mut h| {
                for t in ["Name", "Advice", "Size", "Share of folder", "Files", "Changed"] {
                    h.col(|ui| {
                        ui.strong(t);
                    });
                }
            })
            .body(|body| {
                body.rows(24.0, self.rows.len(), |mut row| {
                    let rr = &self.rows[row.index()];
                    let Some(n) = r.root.get(&rr.path) else { return };
                    let parent_size = if rr.path.is_empty() { n.size } else { r.root.get(&rr.path[..rr.path.len() - 1]).map_or(n.size, |p| p.size) };
                    row.set_selected(selected.as_ref() == Some(&rr.path));
                    row.col(|ui| {
                        ui.add_space(rr.depth as f32 * 16.0);
                        if expander(ui, n.is_dir() && !n.children.is_empty(), n.expanded) {
                            toggle = Some(rr.path.clone());
                        }
                        kind_icon(ui, n.kind, pal.weak);
                        let name = if rr.path.is_empty() { r.root_path.display().to_string() } else { n.name.to_string() };
                        let text = if n.kind == Kind::Skipped || n.kind == Kind::Unreadable {
                            RichText::new(name).color(pal.weak)
                        } else {
                            RichText::new(name)
                        };
                        ui.add(egui::Label::new(text).truncate().selectable(false));
                    });
                    row.col(|ui| {
                        let l = n.level();
                        let resp = badge(ui, l, true, !n.own_rule);
                        if l != Level::Unknown {
                            let title = n.rule.map_or("", |id| advice::rule(id).title);
                            let how = if n.own_rule { String::new() } else { " (from the folder it's in)".into() };
                            resp.on_hover_text(format!("{}: {title}{how}", l.label()));
                        }
                    });
                    row.col(|ui| right_label(ui, fmt_size(n.size)));
                    row.col(|ui| {
                        let frac = if parent_size > 0 { n.size as f32 / parent_size as f32 } else { 0.0 };
                        share_bar(ui, frac, pal.accent.gamma_multiply(0.85));
                        ui.weak(format!("{:.0}%", frac * 100.0));
                    });
                    row.col(|ui| {
                        if n.is_dir() {
                            right_label(ui, RichText::new(fmt_count(n.files)).color(pal.weak));
                        }
                    });
                    row.col(|ui| {
                        ui.weak(fmt_age(n.modified, self.now));
                    });
                    let resp = row.response();
                    if resp.clicked() {
                        select = Some(rr.path.clone());
                    }
                    if resp.double_clicked() && n.is_dir() {
                        toggle = Some(rr.path.clone());
                    }
                    let path = rr.path.clone();
                    resp.context_menu(|ui| {
                        select = Some(path.clone());
                        if ui.button("Show in file manager").clicked() {
                            let _ = opener::reveal(tree::full_path(&r.root_path, &r.root, &path));
                            ui.close();
                        }
                        if n.is_dir() && ui.button("Show in map").clicked() {
                            self.map_root = path.clone();
                            self.tab = Tab::Map;
                            ui.close();
                        }
                    });
                });
            });
        if let Some(p) = select {
            self.selected = Some(p);
        }
        if let Some(p) = toggle
            && let Some(n) = self.result.as_mut().and_then(|r| r.root.get_mut(&p))
        {
            n.expanded = !n.expanded;
            self.rows_dirty = true;
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if self.tab != Tab::Folders || self.confirm.is_some() || ctx.egui_wants_keyboard_input() || self.result.is_none() {
            return;
        }
        let Some(sel) = self.selected.clone() else { return };
        let pos = self.rows.iter().position(|r| r.path == sel);
        let (down, up, right, left, del) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::Delete),
            )
        });
        if let Some(p) = pos {
            if down && p + 1 < self.rows.len() {
                self.selected = Some(self.rows[p + 1].path.clone());
                self.scroll_to_selected = true;
            }
            if up && p > 0 {
                self.selected = Some(self.rows[p - 1].path.clone());
                self.scroll_to_selected = true;
            }
        }
        if (right || left)
            && let Some(n) = self.result.as_mut().and_then(|r| r.root.get_mut(&sel))
        {
            if right && n.is_dir() && !n.expanded {
                n.expanded = true;
                self.rows_dirty = true;
            } else if left && n.expanded {
                n.expanded = false;
                self.rows_dirty = true;
            } else if left && !sel.is_empty() {
                self.selected = Some(sel[..sel.len() - 1].to_vec());
                self.scroll_to_selected = true;
            }
        }
        if del {
            self.ask_trash(sel);
        }
    }

    // -------------------------------------------------------------- map view

    fn map(&mut self, ui: &mut egui::Ui) {
        let Some(r) = &self.result else { return };
        if r.root.get(&self.map_root).is_none() {
            self.map_root.clear();
        }
        let dark = ui.visuals().dark_mode;
        let pal = palette(ui);
        let mut new_root = None;
        let mut select = None;
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.map_root.is_empty(), egui::Button::new("Up one level")).clicked() {
                new_root = Some(self.map_root[..self.map_root.len() - 1].to_vec());
            }
            // Breadcrumbs
            let mut n = &r.root;
            if ui.link(r.root_path.display().to_string()).clicked() {
                new_root = Some(vec![]);
            }
            for (depth, &i) in self.map_root.iter().enumerate() {
                n = &n.children[i as usize];
                ui.weak("›");
                if ui.link(&*n.name).clicked() {
                    new_root = Some(self.map_root[..=depth].to_vec());
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.weak("Click to select · double-click a folder to zoom in");
            });
        });
        ui.add_space(4.0);
        let base = r.root.get(&self.map_root).unwrap();
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 6.0, pal.card);
        // Through the response, so clicks on a dialog or menu above the map don't reach it.
        let hover = resp.hover_pos();
        let (clicked, double) = (resp.clicked(), resp.double_clicked());
        let mut hovered: Option<(Vec<u32>, egui::Rect)> = None;

        // Nested tiles: every folder big enough to read gets a title strip and its contents inside.
        let mut tiles = Vec::new();
        let mut path = self.map_root.clone();
        map_tiles(base, rect.shrink(2.0), &mut path, 0, &mut tiles);
        let selected = self.selected.clone();
        for t in &tiles {
            let n = r.root.get(&t.path).unwrap();
            let fill = map_fill(n, dark);
            painter.rect(t.rect, 2.0, fill, Stroke::new(1.0, pal.bg), egui::StrokeKind::Inside);
            if t.title && t.rect.width() > 40.0 {
                let label = format!("{}  {}", n.name, fmt_size(n.size));
                let size = if t.depth == 0 { 12.5 } else { 11.5 };
                painter.with_clip_rect(t.rect.shrink(2.0)).text(
                    t.rect.min + egui::vec2(5.0, 2.0),
                    egui::Align2::LEFT_TOP,
                    label,
                    egui::FontId::proportional(size),
                    theme::text_on(fill),
                );
            }
            if hover.is_some_and(|h| t.rect.contains(h)) {
                // Tiles are drawn parents first, so the last hit is the deepest.
                hovered = Some((t.path.clone(), t.rect));
            }
        }
        if let Some(t) = selected.as_ref().and_then(|sel| tiles.iter().find(|t| &t.path == sel)) {
            painter.rect_stroke(t.rect, 2.0, Stroke::new(2.5, pal.accent), egui::StrokeKind::Inside);
        }
        if let Some((path, hr)) = &hovered {
            painter.rect_stroke(*hr, 2.0, Stroke::new(1.5, pal.text), egui::StrokeKind::Inside);
            if let Some(n) = r.root.get(path) {
                let title = n.rule.map_or(String::new(), |id| format!("\n{}: {}", n.level().label(), advice::rule(id).title));
                egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::unique("map_tip"), egui::PopupAnchor::Pointer)
                    .show(|ui| ui.label(format!("{}\n{}{}", n.name, fmt_size(n.size), title)));
            }
            if clicked {
                select = Some(path.clone());
            }
            if double {
                // Zoom into the folder that was double-clicked (or the one holding a file).
                let target = if r.root.get(path).is_some_and(|n| n.is_dir() && !n.children.is_empty()) {
                    path.clone()
                } else {
                    path[..path.len() - 1].to_vec()
                };
                new_root = Some(target);
            }
        }
        if let Some(p) = select {
            self.selected = Some(p);
        }
        if let Some(p) = new_root {
            self.map_root = p;
        }
    }

    // -------------------------------------------------------------- suggestions

    fn suggestions(&mut self, ui: &mut egui::Ui) {
        let Some(r) = &self.result else { return };
        let (safe, tool) = crate::report::totals(r);
        let dark = ui.visuals().dark_mode;
        let mut show = None;
        let mut trash = None;
        let busy = self.trashing.is_some();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if r.suggestions.is_empty() {
                ui.add_space(20.0);
                ui.label("Nothing obvious to clean up here. Look at the biggest folders and files instead: the Folders and Largest files tabs, sorted by size.");
                return;
            }
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(fmt_size(safe)).size(26.0).strong().color(level_color(Level::Safe, dark)));
                    ui.vertical(|ui| {
                        ui.label(RichText::new("can probably be freed safely").strong());
                        ui.weak("Caches, temporary files and build output: things that get rebuilt or aren't needed.");
                    });
                    if tool > 0 {
                        ui.add_space(24.0);
                        ui.label(RichText::new(format!("up to {}", fmt_size(tool))).size(26.0).strong().color(level_color(Level::Tool, dark)));
                        ui.vertical(|ui| {
                            ui.label(RichText::new("more with the right tool").strong());
                            ui.weak("System clean-ups that need a proper tool rather than deleting files.");
                        });
                    }
                });
            });
            ui.add_space(8.0);
            for sg in &r.suggestions {
                let Some(n) = r.root.get(&sg.path) else { continue };
                let rule = advice::rule(sg.rule);
                let full = tree::full_path(&r.root_path, &r.root, &sg.path);
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        badge(ui, rule.level, false, false);
                        ui.label(RichText::new(rule.title).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            // The main action always sits in the same slot at the far right.
                            let slot = egui::vec2(150.0, 26.0);
                            match actions::allowed(n, sg.path.is_empty()) {
                                Allowed::Yes { act, .. } => {
                                    let label = if act == Act::Contents { "Empty folder…" } else { "Move to bin…" };
                                    if ui.add_enabled(!busy, egui::Button::new(label).min_size(slot)).clicked() {
                                        trash = Some(sg.path.clone());
                                    }
                                }
                                Allowed::No(_) => {
                                    if ui.add_sized(slot, egui::Button::new("How to clean it")).clicked() {
                                        show = Some(sg.path.clone());
                                    }
                                }
                            }
                            if ui.button("Show").clicked() {
                                show = Some(sg.path.clone());
                            }
                            ui.label(RichText::new(fmt_size(sg.size)).strong().size(15.0));
                        });
                    });
                    ui.add(egui::Label::new(RichText::new(full.display().to_string()).small().weak()).truncate());
                    rich_text(ui, rule.why);
                });
                ui.add_space(6.0);
            }
        });
        if let Some(p) = show {
            self.reveal(&p);
        }
        if let Some(p) = trash {
            self.selected = Some(p.clone());
            self.ask_trash(p);
        }
    }

    // -------------------------------------------------------------- largest files

    fn largest_files(&mut self, ui: &mut egui::Ui) {
        let Some(r) = &self.result else { return };
        let pal = palette(ui);
        let mut select = None;
        let mut reveal = None;
        let selected = self.selected.clone();
        TableBuilder::new(ui)
            .id_salt("largest")
            .striped(true)
            .resizable(true)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::initial(300.0).at_least(160.0).clip(true))
            .column(Column::initial(84.0))
            .column(Column::initial(60.0))
            .column(Column::initial(104.0))
            .column(Column::remainder().clip(true))
            .header(24.0, |mut h| {
                for t in ["File", "Size", "Advice", "Changed", "Folder"] {
                    h.col(|ui| {
                        ui.strong(t);
                    });
                }
            })
            .body(|body| {
                body.rows(24.0, r.largest.len(), |mut row| {
                    let (path, size) = &r.largest[row.index()];
                    let Some(n) = r.root.get(path) else { return };
                    row.set_selected(selected.as_ref() == Some(path));
                    row.col(|ui| {
                        ui.add(egui::Label::new(&*n.name).truncate().selectable(false));
                    });
                    row.col(|ui| right_label(ui, fmt_size(*size)));
                    row.col(|ui| {
                        badge(ui, n.level(), true, !n.own_rule);
                    });
                    row.col(|ui| {
                        ui.weak(fmt_age(n.modified, self.now));
                    });
                    row.col(|ui| {
                        let folder = tree::full_path(&r.root_path, &r.root, &path[..path.len().saturating_sub(1)]);
                        ui.add(egui::Label::new(RichText::new(folder.display().to_string()).color(pal.weak)).truncate().selectable(false));
                    });
                    let resp = row.response();
                    if resp.clicked() {
                        select = Some(path.clone());
                    }
                    if resp.double_clicked() {
                        reveal = Some(path.clone());
                    }
                });
            });
        if let Some(p) = select {
            self.selected = Some(p);
        }
        if let Some(p) = reveal {
            self.reveal(&p);
        }
    }

    // -------------------------------------------------------------- file types

    fn types(&mut self, ui: &mut egui::Ui) {
        let Some(r) = &self.result else { return };
        let pal = palette(ui);
        let total = r.root.size.max(1);
        TableBuilder::new(ui)
            .id_salt("types")
            .striped(true)
            .resizable(true)
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::initial(120.0))
            .column(Column::initial(90.0))
            .column(Column::initial(150.0))
            .column(Column::initial(100.0))
            .column(Column::remainder().clip(true))
            .header(24.0, |mut h| {
                for t in ["Type", "Size", "Share", "Files", "What it usually is"] {
                    h.col(|ui| {
                        ui.strong(t);
                    });
                }
            })
            .body(|body| {
                body.rows(24.0, r.types.len().min(300), |mut row| {
                    let t = &r.types[row.index()];
                    row.col(|ui| {
                        ui.label(if t.ext.is_empty() { "(no extension)".to_string() } else { format!(".{}", t.ext) });
                    });
                    row.col(|ui| right_label(ui, fmt_size(t.bytes)));
                    row.col(|ui| {
                        let frac = t.bytes as f32 / total as f32;
                        share_bar(ui, frac, pal.accent.gamma_multiply(0.85));
                        ui.weak(format!("{:.1}%", frac * 100.0));
                    });
                    row.col(|ui| right_label(ui, RichText::new(fmt_count(t.files)).color(pal.weak)));
                    row.col(|ui| {
                        ui.weak(describe_ext(&t.ext));
                    });
                });
            });
    }

    // -------------------------------------------------------------- details panel

    fn details(&mut self, ui: &mut egui::Ui) {
        let Some(r) = &self.result else { return };
        let Some(path) = self.selected.clone() else {
            ui.label("Select something to see what it is and whether it's safe to delete.");
            ui.add_space(10.0);
            legend(ui);
            return;
        };
        let Some(n) = r.root.get(&path) else { return };
        let dark = ui.visuals().dark_mode;
        let full = tree::full_path(&r.root_path, &r.root, &path);
        let title = if path.is_empty() {
            r.root_path.file_name().map_or_else(|| r.root_path.display().to_string(), |f| f.to_string_lossy().into_owned())
        } else {
            n.name.to_string()
        };
        let title = if title.contains('\\') { title.rsplit('\\').next().unwrap_or_default().to_string() } else { title };
        ui.label(RichText::new(title).heading().strong());
        ui.add(egui::Label::new(RichText::new(full.display().to_string()).small().weak()).wrap());
        ui.add_space(6.0);
        egui::Grid::new("facts").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
            ui.weak("Size on disk");
            ui.label(RichText::new(fmt_size(n.size)).strong());
            ui.end_row();
            if !path.is_empty() {
                ui.weak("Share of scan");
                ui.label(format!("{:.1}%", n.size as f64 * 100.0 / r.root.size.max(1) as f64));
                ui.end_row();
            }
            if n.is_dir() {
                ui.weak("Files inside");
                ui.label(fmt_count(n.files));
                ui.end_row();
            }
            if n.modified > 0 {
                ui.weak(if n.is_dir() { "Newest change" } else { "Last changed" });
                ui.label(fmt_age(n.modified, self.now));
                ui.end_row();
            }
        });
        ui.add_space(10.0);

        let level = n.level();
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            badge(ui, level, false, false);
            ui.add_space(4.0);
            match n.rule {
                Some(id) => {
                    let rule = advice::rule(id);
                    ui.label(RichText::new(rule.title).strong().size(15.5).color(level_color(level, dark)));
                    if !n.own_rule {
                        let owner = match nearest_rule_owner(&r.root, &path) {
                            Some(p) if p.is_empty() => format!("\u{201c}{}\u{201d}", r.root_path.display()),
                            Some(p) => format!("\u{201c}{}\u{201d}", r.root.get(&p).map_or("", |o| &o.name)),
                            None => "a folder above it".into(),
                        };
                        ui.weak(format!("Because it's inside {owner}"));
                    }
                    ui.add_space(4.0);
                    rich_text(ui, rule.why);
                    ui.add_space(6.0);
                    ui.label(RichText::new(if rule.level == Level::Tool { "How to clean it properly" } else { "What to do" }).strong());
                    rich_text(ui, rule.how);
                }
                None => {
                    ui.label(
                        RichText::new(match n.kind {
                            Kind::Skipped => "Not followed",
                            Kind::Unreadable => "Couldn't be read",
                            _ => "Not recognised",
                        })
                        .strong()
                        .size(15.5),
                    );
                    ui.add_space(4.0);
                    match n.kind {
                        Kind::Skipped => {
                            ui.label("This is a shortcut-style link, or another drive mounted here. DiskSage counts things where they really live, so it doesn't look inside. Scan it separately if you want to.");
                        }
                        Kind::Unreadable => {
                            ui.label(if cfg!(windows) {
                                "Windows didn't let DiskSage open this folder. Run DiskSage as administrator to include it."
                            } else {
                                "The system didn't let DiskSage open this folder. It probably belongs to another user or the system."
                            });
                        }
                        _ => {
                            ui.label(advice::UNKNOWN_WHY);
                            ui.add_space(4.0);
                            ui.label(advice::UNKNOWN_HOW);
                        }
                    }
                }
            }
        });
        ui.add_space(10.0);

        let mut error = None;
        let mut to_map = None;
        let mut ask = false;
        ui.horizontal(|ui| {
            if ui.button("Show in file manager").clicked()
                && let Err(e) = opener::reveal(&full)
            {
                error = Some(format!("Couldn't open the file manager: {e}"));
            }
            if n.is_dir() && ui.button("Show in map").clicked() {
                to_map = Some(if n.children.is_empty() { path[..path.len().saturating_sub(1)].to_vec() } else { path.clone() });
            }
        });
        ui.add_space(6.0);
        // The delete action keeps one slot; when it isn't available the reason goes in its place.
        let busy = self.trashing.is_some();
        match actions::allowed(n, path.is_empty()) {
            Allowed::Yes { act, .. } => {
                let bin = bin(Some(r));
                let label = if act == Act::Contents { format!("Empty this folder (to the {bin})…") } else { format!("Move to the {bin}…") };
                ask = ui.add_enabled(!busy, egui::Button::new(label).min_size(egui::vec2(ui.available_width(), 30.0))).clicked();
            }
            Allowed::No(why) => {
                let force = if self.prefs.advanced { actions::forced(n, path.is_empty()) } else { None };
                match force {
                    Some(act) => {
                        let label = if act == Act::Contents { "Empty anyway (advanced)…" } else { "Delete anyway (advanced)…" };
                        let text = RichText::new(label).color(level_color(Level::Keep, ui.visuals().dark_mode));
                        ask = ui.add_enabled(!busy, egui::Button::new(text).min_size(egui::vec2(ui.available_width(), 30.0))).clicked();
                    }
                    None => {
                        ui.add_enabled(false, egui::Button::new("Can't be deleted from here").min_size(egui::vec2(ui.available_width(), 30.0)));
                    }
                }
                ui.weak(why);
            }
        }
        if let Some(e) = error {
            self.say(e, true);
        }
        if let Some(m) = to_map {
            self.map_root = m;
            self.tab = Tab::Map;
        }
        if ask {
            self.ask_trash(path);
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = &mut self.confirm else { return };
        let Some(r) = &self.result else { return };
        let Some(n) = r.root.get(&c.path) else {
            self.confirm = None;
            return;
        };
        let bin = bin(Some(r));
        let name = if c.path.is_empty() { r.root_path.display().to_string() } else { n.name.to_string() };
        let mut go = false;
        let mut close = false;
        let dark = ctx.theme() == egui::Theme::Dark;
        let modal = egui::Modal::new(egui::Id::unique("confirm")).show(ctx, |ui| {
            ui.set_width(440.0);
            let q = if c.act == Act::Contents {
                format!("Move everything inside \u{201c}{}\u{201d} to the {bin}?", short_name(&name))
            } else {
                format!("Move \u{201c}{}\u{201d} to the {bin}?", short_name(&name))
            };
            ui.label(RichText::new(q).strong().size(16.0));
            ui.add_space(4.0);
            if n.kind == Kind::Unreadable {
                ui.label("DiskSage couldn't open this folder, so it doesn't know how much is inside.");
            } else {
                ui.label(format!("{} in {} file{}.", fmt_size(n.size), fmt_count(n.files), if n.files == 1 { "" } else { "s" }));
            }
            if n.incomplete {
                ui.label("The scan was stopped early, so there may be more inside than this.");
            }
            if let Some(id) = n.rule {
                let rule = advice::rule(id);
                ui.horizontal(|ui| {
                    badge(ui, rule.level, false, false);
                    ui.colored_label(level_color(rule.level, dark), rule.title);
                });
            }
            if c.forced {
                ui.add_space(6.0);
                ui.colored_label(
                    level_color(Level::Keep, dark),
                    "DiskSage advises against this (see why on the right). Only go ahead if you're sure.",
                );
            }
            ui.add_space(6.0);
            ui.weak(format!("You can put it back from the {bin} if you change your mind. The space is only freed once you empty the {bin}."));
            if c.check {
                ui.add_space(6.0);
                let text = if c.forced {
                    "I understand the risk and want to delete it anyway"
                } else if n.rule.is_none() {
                    "I know what this is and I don't need it"
                } else {
                    "I've checked and I don't need this"
                };
                ui.checkbox(&mut c.checked, text);
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add_sized([110.0, 30.0], egui::Button::new("Cancel")).clicked() {
                    close = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ok = !c.check || c.checked;
                    let label = if c.act == Act::Contents { format!("Empty to the {bin}") } else { format!("Move to the {bin}") };
                    if ui.add_enabled(ok, egui::Button::new(RichText::new(label).strong()).min_size(egui::vec2(170.0, 30.0))).clicked() {
                        go = true;
                    }
                });
            });
        });
        if modal.should_close() {
            close = true;
        }
        if go {
            let c = self.confirm.take().unwrap();
            self.do_trash(&c);
        } else if close {
            self.confirm = None;
        }
    }
}

struct Tile {
    path: Vec<u32>,
    rect: egui::Rect,
    depth: usize,
    /// Has a title strip with its name.
    title: bool,
}

/// The smallest tile worth drawing, in square pixels.
const MIN_TILE: f32 = 40.0;

/// The most tiles drawn for one folder, to keep the map quick with tens of thousands of files.
const MAX_TILES: usize = 1000;

/// Lays out `node`'s children inside `area`, recursing into folders while there's room.
fn map_tiles(node: &Node, area: egui::Rect, path: &mut Vec<u32>, depth: usize, out: &mut Vec<Tile>) {
    // Only what's big enough to see, but scaled to the whole folder, so thousands of small files
    // leave their space blank instead of the first few passing for all of it.
    let total: u64 = node.children.iter().map(|c| c.size).sum();
    let smallest = total as f32 / area.area().max(1.0) * MIN_TILE;
    let kids: Vec<u64> = node.children.iter().map(|c| c.size).take_while(|&s| s > 0 && s as f32 >= smallest).take(MAX_TILES).collect();
    for (i, rect) in treemap::layout(&kids, total, area).into_iter().enumerate() {
        if !rect.is_positive() {
            continue;
        }
        let c = &node.children[i];
        path.push(i as u32);
        let roomy = rect.width() > 60.0 && rect.height() > 44.0;
        let title = roomy || rect.width() > 50.0 && rect.height() > 18.0;
        out.push(Tile { path: path.clone(), rect, depth, title });
        if c.is_dir() && !c.children.is_empty() && depth < 8 && rect.width() > 14.0 && rect.height() > 14.0 {
            let inner =
                if roomy { egui::Rect::from_min_max(rect.min + egui::vec2(3.0, 18.0), rect.max - egui::vec2(3.0, 3.0)) } else { rect.shrink(2.0) };
            if inner.is_positive() {
                map_tiles(c, inner, path, depth + 1, out);
            }
        }
        path.pop();
    }
}

/// Items with their own advice get the level's colour; inherited advice is only a faint tint, so
/// the things worth looking at stand out.
fn map_fill(n: &Node, dark: bool) -> Color32 {
    let full = level_fill(n.level(), dark);
    if n.own_rule {
        return full;
    }
    // "Check first" is inherited by everything in a home folder; tinting all of it would drown
    // out the rest. Safe, tool and keep areas stay clearly coloured all the way down.
    let t = match n.level() {
        Level::Review => 0.22,
        Level::Unknown => 0.0,
        _ => 0.8,
    };
    let base = if dark { Color32::from_gray(0x34) } else { Color32::from_gray(0xd8) };
    let mix = |a: u8, b: u8| (f32::from(b) + (f32::from(a) - f32::from(b)) * t).round() as u8;
    Color32::from_rgb(mix(full.r(), base.r()), mix(full.g(), base.g()), mix(full.b(), base.b()))
}

fn nearest_rule_owner(root: &Node, path: &[u32]) -> Option<Vec<u32>> {
    (0..path.len()).rev().map(|d| &path[..d]).find(|p| root.get(p).is_some_and(|n| n.own_rule)).map(<[u32]>::to_vec)
}

fn scanning_view(ui: &mut egui::Ui, run: &Running) {
    let p = &run.progress;
    let bytes = p.bytes.load(Ordering::Relaxed);
    let files = p.files.load(Ordering::Relaxed);
    let dirs = p.dirs.load(Ordering::Relaxed);
    let pal = palette(ui);
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.set_max_width(620.0);
        ui.heading(format!("Measuring {}", run.path.display()));
        ui.add_space(12.0);
        match run.expected {
            Some(total) if total > 0 => {
                let frac = (bytes as f32 / total as f32).min(0.99);
                ui.add(egui::ProgressBar::new(frac).desired_width(560.0).fill(pal.accent.gamma_multiply(0.7)));
            }
            _ => {
                ui.spinner();
            }
        }
        ui.add_space(10.0);
        ui.label(RichText::new(format!("{} found in {} files and {} folders", fmt_size(bytes), fmt_count(files), fmt_count(dirs))).size(16.0));
        ui.weak(format!("{:.0} s", run.started.elapsed().as_secs_f32()));
        ui.add_space(6.0);
        let cur = p.current.lock().map(|c| c.clone()).unwrap_or_default();
        ui.add(egui::Label::new(RichText::new(cur).small().weak()).truncate());
        if p.cancel.load(Ordering::Relaxed) {
            ui.add_space(6.0);
            ui.label("Stopping…");
        }
    });
}

fn legend(ui: &mut egui::Ui) {
    let rows = [
        (Level::Safe, "Temporary files, caches and build output. Deleting them loses nothing."),
        (Level::Tool, "Space you can win back, but through the proper tool. DiskSage tells you which."),
        (Level::Review, "Probably your own files. Only you know whether you still need them."),
        (Level::Keep, "Your system or a program needs it. Leave it alone."),
        (Level::Unknown, "DiskSage doesn't recognise it. If you don't know what it is, don't delete it."),
    ];
    egui::Grid::new("legend").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        for (l, text) in rows {
            badge(ui, l, false, false);
            ui.label(text);
            ui.end_row();
        }
    });
}

fn describe_ext(ext: &str) -> &'static str {
    match ext {
        "" => "Files without an extension: often program data or system files",
        "mp4" | "mkv" | "mov" | "avi" | "wmv" | "m4v" | "webm" => "Video",
        "jpg" | "jpeg" | "png" | "heic" | "gif" | "webp" | "raw" | "cr2" | "nef" | "arw" | "dng" | "tif" | "tiff" | "bmp" => "Picture",
        "mp3" | "flac" | "wav" | "m4a" | "aac" | "ogg" | "opus" | "aif" | "aiff" => "Audio",
        "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "xz" | "zst" | "bz2" => "Archive (compressed bundle of files)",
        "iso" | "img" | "dmg" => "Disc image or installer",
        "exe" | "msi" | "msix" | "appimage" | "deb" | "rpm" | "pkg" => "Program or installer",
        "dll" | "so" | "dylib" | "sys" => "Program library or driver",
        "vdi" | "vmdk" | "vhd" | "vhdx" | "qcow2" | "hdd" => "Virtual machine disk",
        "pdf" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "txt" | "rtf" => "Document",
        "pst" | "ost" => "Outlook mailbox",
        "log" => "Log file",
        "tmp" | "temp" => "Temporary file",
        "dmp" | "mdmp" | "hdmp" => "Crash dump",
        "pak" | "vpk" | "bsa" | "ba2" | "upk" | "uasset" | "forge" | "bundle" | "assets" | "big" => "Game data",
        "db" | "sqlite" | "sqlite3" | "ldb" | "mdb" => "Database",
        "js" | "ts" | "py" | "rs" | "c" | "h" | "cpp" | "java" | "cs" | "go" => "Source code",
        "rlib" | "rmeta" | "o" | "obj" | "pdb" | "lib" | "a" | "class" | "jar" => "Build output",
        "psd" | "kra" | "xcf" | "blend" | "fbx" | "obj3d" => "Design or 3D project",
        "bak" | "old" => "Backup copy",
        "torrent" => "Download link file",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_folders_are_understood() {
        assert_eq!(typed_path("  /data/x "), PathBuf::from("/data/x"));
        assert_eq!(typed_path("\"/data/my files\""), PathBuf::from("/data/my files"));
        assert_eq!(typed_path("~/x"), home_dir().unwrap().join("x"));
        assert_eq!(typed_path("~"), home_dir().unwrap());
        assert_eq!(typed_path("~old"), PathBuf::from("~old"));
        if cfg!(windows) {
            assert_eq!(typed_path("D:"), PathBuf::from("D:\\"));
        }
    }

    #[test]
    fn the_map_keeps_the_scale_with_many_small_files() {
        let mut root = crate::demo::build().root;
        let tiny = |i: usize| Node {
            name: i.to_string().into(),
            size: 1,
            files: 1,
            modified: 0,
            children: vec![],
            kind: Kind::File,
            rule: None,
            own_rule: false,
            holds_protected: false,
            incomplete: false,
            expanded: false,
        };
        root.children = std::iter::once(Node { size: 100_000, ..tiny(0) }).chain((1..=100_000).map(tiny)).collect();
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 500.0));
        let mut tiles = vec![];
        map_tiles(&root, area, &mut vec![], 0, &mut tiles);
        assert_eq!(tiles.len(), 1);
        assert!((tiles[0].rect.area() / area.area() - 0.5).abs() < 0.01, "half the bytes, half the map");
    }
}
