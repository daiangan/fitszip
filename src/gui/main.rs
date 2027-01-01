//! fitszip with a window: add files or a folder, compress or decompress them.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[path = "../files.rs"]
mod files;
mod work;

use eframe::egui::{self, Align, Color32, FontData, FontDefinitions, FontFamily, FontId, Layout, RichText, Sense, Stroke, TextStyle, Ui, ViewportCommand};
use files::Fail;
use fitszip::{Error, Level};
use std::{path::{Path, PathBuf}, process::Command, sync::{atomic::{AtomicBool, Ordering}, mpsc::{channel, Receiver}, Arc}, thread};
use work::{Event, Existing, Item, Mode, Problem, State};

const BLUE: Color32 = Color32::from_rgb(24, 95, 165);
const GREEN: Color32 = Color32::from_rgb(47, 107, 18);
const RED: Color32 = Color32::from_rgb(163, 45, 45);
const AMBER: Color32 = Color32::from_rgb(133, 79, 11);
const GRAY: Color32 = Color32::from_rgb(92, 97, 104);
const LINE: Color32 = Color32::from_rgb(225, 227, 230);
const EDGE: Color32 = Color32::from_rgb(185, 189, 195);
const INK: Color32 = Color32::from_rgb(28, 28, 28);

/// A question that has to be answered before going on.
enum Ask { Existing(usize), Mixed(Vec<(Mode, Item)>) }

struct App {
    spanish: bool,
    mode: Mode,
    /// One list for each mode.
    lists: [Vec<Item>; 2],
    level: Level,
    /// Where to write; None is next to each file.
    folder: Option<PathBuf>,
    message: Option<String>,
    ask: Option<Ask>,
    scans: Vec<(Receiver<Vec<(Mode, Item)>>, Option<Mode>)>,
    running: Option<(Receiver<Event>, Arc<AtomicBool>)>,
    closing: bool,
}

impl App {
    fn new(spanish: bool) -> Self {
        App { spanish, mode: Mode::Compress, lists: Default::default(), level: Level::Fast, folder: None, message: None, ask: None, scans: Vec::new(), running: None, closing: false }
    }
    fn t<'a>(&self, spanish: &'a str, english: &'a str) -> &'a str { if self.spanish { spanish } else { english } }
    fn list(&self) -> &Vec<Item> { &self.lists[self.mode as usize] }
    fn list_mut(&mut self) -> &mut Vec<Item> { &mut self.lists[self.mode as usize] }
    fn waiting(&self) -> usize { self.list().iter().filter(|i| matches!(i.state, State::Waiting)).count() }
    fn size(&self, b: u64) -> String {
        let (v, u) = match b { 0..=999 => return format!("{b} B"), 1_000..=999_949 => (b as f64 / 1e3, "kB"), 999_950..=999_949_999 => (b as f64 / 1e6, "MB"), _ => (b as f64 / 1e9, "GB") };
        let s = format!("{v:.1} {u}");
        if self.spanish { s.replace('.', ",") } else { s }
    }
    fn files(&self, n: usize) -> String { format!("{n} {}", if n == 1 { self.t("archivo", "file") } else { self.t("archivos", "files") }) }

    /// Looks for files in the background, since a folder can be large. With `only`, files of the other kind are left out.
    fn add(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, only: Option<Mode>) {
        if paths.is_empty() { return; }
        let (tx, rx) = channel(); let ctx = ctx.clone();
        thread::spawn(move || { let _ = tx.send(work::scan(&paths)); ctx.request_repaint(); });
        self.scans.push((rx, only));
    }
    fn found(&mut self, found: Vec<(Mode, Item)>, only: Option<Mode>) {
        let has = |m| found.iter().any(|(k, _)| *k == m);
        match (has(Mode::Compress), has(Mode::Decompress), only) {
            (true, true, None) => self.ask = Some(Ask::Mixed(found)),
            (c, d, Some(m)) if if m == Mode::Compress { c } else { d } => self.append(found, m),
            (true, _, _) => self.append(found, Mode::Compress),
            (_, true, _) => self.append(found, Mode::Decompress),
            _ => self.message = Some(self.t("No hay archivos FITS ni .fzip en lo que has añadido.", "There are no FITS or .fzip files in what you added.").into()),
        }
    }
    fn append(&mut self, found: Vec<(Mode, Item)>, mode: Mode) {
        self.mode = mode; self.message = None;
        for (_, i) in found.into_iter().filter(|(k, _)| *k == mode) {
            let l = self.list_mut();
            match l.iter_mut().find(|o| o.path == i.path) { Some(o) => *o = i, None => l.push(i) }
        }
    }
    fn start(&mut self, ctx: &egui::Context, existing: Option<Existing>) {
        let (mode, level, folder) = (self.mode, self.level, self.folder.clone());
        match work::plan(self.list_mut(), mode, folder.as_deref(), existing) {
            Err(n) => self.ask = Some(Ask::Existing(n)),
            Ok(jobs) => {
                let (tx, rx) = channel(); let cancel = Arc::new(AtomicBool::new(false));
                let (c, ctx) = (cancel.clone(), ctx.clone());
                thread::spawn(move || work::run(jobs, mode, level, c, tx, || ctx.request_repaint()));
                self.running = Some((rx, cancel));
                self.message = Some(match mode { Mode::Compress => self.t("Comprimiendo y comprobando…", "Compressing and checking…"), Mode::Decompress => self.t("Descomprimiendo y comprobando…", "Decompressing and checking…") }.into());
            }
        }
    }
    fn cancel(&mut self) {
        if let Some((_, c)) = &self.running { c.store(true, Ordering::Relaxed); self.message = Some(self.t("Terminando el archivo en curso…", "Finishing the current file…").into()); }
    }
    fn receive(&mut self) {
        let mut found = Vec::new();
        // While a question is open or files are being processed, what was added waits for its turn.
        if self.ask.is_none() && self.running.is_none() {
            self.scans.retain(|(rx, only)| match rx.try_recv() { Ok(f) => { found.push((f, *only)); false } Err(e) => e == std::sync::mpsc::TryRecvError::Empty });
        }
        for (f, only) in found { self.found(f, only); }
        let events: Vec<Event> = self.running.iter().flat_map(|(rx, _)| rx.try_iter()).collect();
        for e in events {
            match e {
                Event::Start(i) => self.list_mut()[i].state = State::Working,
                Event::End(i, s) => self.list_mut()[i].state = s,
                Event::Finished => {
                    let cancelled = self.running.take().is_some_and(|(_, c)| c.load(Ordering::Relaxed)) && self.waiting() > 0;
                    self.message = Some(self.summary(cancelled));
                }
            }
        }
    }
    fn summary(&self, cancelled: bool) -> String {
        let (mut n, mut before, mut after, mut failed, mut skipped, mut unchecked) = (0, 0, 0, 0, 0, 0);
        for i in self.list() {
            match &i.state {
                State::Done { size, checked, .. } => { n += 1; before += i.size; after += size; unchecked += usize::from(!checked); }
                State::Failed(_) => failed += 1, State::Skipped => skipped += 1, _ => {}
            }
        }
        let mut s = String::from(if cancelled { self.t("Cancelado. ", "Cancelled. ") } else if n > 0 { self.t("Listo. ", "Done. ") } else { "" });
        if n > 0 {
            s += &match self.mode {
                Mode::Compress if after < before => format!("{} → {}. {} {}.", self.size(before), self.size(after), self.t("Ahorras", "You save"), self.size(before - after)),
                Mode::Compress => format!("{} → {}.", self.size(before), self.size(after)),
                Mode::Decompress if unchecked > 0 => format!("{} {}.", self.files(n), self.t("descomprimidos", "decompressed")),
                Mode::Decompress if self.spanish => format!("{} {} al original.", self.files(n), if n == 1 { "recuperado, idéntico" } else { "recuperados, idénticos" }),
                Mode::Decompress => format!("{} recovered, identical to the original.", self.files(n)),
            };
        }
        if skipped > 0 { s += &format!(" {} {}.", self.t("Saltados:", "Skipped:"), skipped); }
        if failed > 0 { s += &format!(" {} {}.", self.t("Con error:", "Failed:"), failed); }
        s.trim().into()
    }
    fn reason(&self, p: &Problem) -> String {
        let full = |e: &std::io::Error| matches!(e.kind(), std::io::ErrorKind::StorageFull);
        match p {
            Problem::File(Fail::Write(_, e)) if full(e) => self.t("no queda espacio en el disco", "the disk is full").into(),
            Problem::File(Fail::Read(_, e)) => format!("{}: {e}", self.t("no se puede leer", "cannot be read")),
            Problem::File(Fail::Write(_, e)) => format!("{}: {e}", self.t("no se puede guardar", "cannot be saved")),
            Problem::File(Fail::Packed(_, Error::NotFitszip)) => self.t("no es un archivo de fitszip", "not a fitszip file").into(),
            Problem::File(Fail::Packed(_, Error::Unsupported)) => self.t("creado con una versión más nueva de fitszip", "written by a newer version of fitszip").into(),
            Problem::File(Fail::Packed(..)) => self.t("el archivo está dañado", "the file is damaged").into(),
            Problem::File(Fail::SameFile | Fail::RoundTrip) | Problem::Crash => self.t("error interno, no se ha guardado nada", "internal error, nothing was saved").into(),
        }
    }

    fn top(&mut self, ui: &mut Ui) {
        let idle = self.running.is_none();
        ui.add_enabled_ui(idle, |ui| {
            egui::Frame::new().fill(Color32::from_rgb(236, 238, 241)).corner_radius(8).inner_margin(4).show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.columns(2, |c| {
                    for (ui, (m, name)) in c.iter_mut().zip([(Mode::Compress, self.t("Comprimir", "Compress")), (Mode::Decompress, self.t("Descomprimir", "Decompress"))]) {
                        let on = self.mode == m;
                        let text = RichText::new(name).color(if on { INK } else { GRAY });
                        let b = egui::Button::new(if on { text.strong() } else { text }).selected(on).fill(if on { Color32::WHITE } else { Color32::TRANSPARENT }).stroke(if on { Stroke::new(1.0, EDGE) } else { Stroke::NONE });
                        if ui.add_sized([ui.available_width(), 34.0], b).clicked() && !on { self.mode = m; self.message = None; }
                    }
                });
            });
        });
        ui.add_space(12.0);
        let over = ui.input(|i| !i.raw.hovered_files.is_empty());
        let r = ui.allocate_ui_with_layout([ui.available_width(), 104.0].into(), Layout::top_down(Align::Center), |ui| {
            ui.set_min_size([ui.available_width(), 104.0].into());
            ui.add_space(20.0);
            ui.label(match self.mode {
                Mode::Compress => self.t("Arrastra aquí tus archivos .fits o .fit, o una carpeta", "Drop your .fits or .fit files here, or a folder"),
                Mode::Decompress => self.t("Arrastra aquí tus archivos .fzip, o una carpeta", "Drop your .fzip files here, or a folder"),
            });
            ui.add_space(6.0);
            let (a, b) = (self.t("Elegir archivos", "Choose files"), self.t("Elegir carpeta", "Choose folder"));
            ui.add_enabled_ui(idle, |ui| ui.columns(2, |c| {
                let (m, ctx) = (self.mode, c[0].ctx().clone());
                c[0].with_layout(Layout::right_to_left(Align::Min), |ui| if ui.button(a).clicked() {
                    let exts: &[&str] = if m == Mode::Compress { &["fits", "fit", "fts"] } else { &["fzip"] };
                    if let Some(p) = rfd::FileDialog::new().add_filter(if m == Mode::Compress { "FITS" } else { "fitszip" }, exts).pick_files() { self.add(&ctx, p, Some(m)); }
                });
                c[1].with_layout(Layout::left_to_right(Align::Min), |ui| if ui.button(b).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() { self.add(&ctx, vec![p], Some(m)); }
                });
            }));
        }).response.rect;
        let s = if over { Stroke::new(2.0, BLUE) } else { Stroke::new(1.0, Color32::from_rgb(154, 160, 168)) };
        ui.painter().extend(egui::Shape::dashed_line(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()], s, 5.0, 4.0));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            let (n, total) = (self.list().len(), self.list().iter().map(|i| i.size).sum());
            let text = if !self.scans.is_empty() && idle { self.t("Buscando archivos…", "Looking for files…").into() } else if n == 0 { self.t("Ningún archivo", "No files").into() } else { format!("{}, {}", self.files(n), self.size(total)) };
            ui.colored_label(GRAY, text);
            if n > 0 && idle {
                let clear = self.t("Vaciar lista", "Clear list");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button(RichText::new(clear).size(13.0)).clicked() { self.list_mut().clear(); self.message = None; });
            }
        });
    }

    fn rows(&mut self, ui: &mut Ui) {
        const H: f32 = 38.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, H, self.list().len(), |ui, range| {
            for i in &self.list()[range] {
                let (rect, resp) = ui.allocate_exact_size([ui.available_width(), H].into(), Sense::hover());
                ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, LINE));
                let (color, status) = match &i.state {
                    State::Waiting => (GRAY, self.t("En espera", "Waiting").to_string()),
                    State::Working => (GRAY, self.t("Trabajando…", "Working…").into()),
                    State::Skipped => (AMBER, self.t("Saltado", "Skipped").into()),
                    State::Failed(_) => (RED, "Error".into()),
                    State::Done { checked: false, .. } => (AMBER, self.t("Sin comprobar", "Not checked").into()),
                    State::Done { .. } if self.mode == Mode::Decompress => (GREEN, self.t("Comprobado", "Checked").into()),
                    State::Done { size, .. } => (GREEN, format!("{:.0} % {}", 100.0 * (1.0 - *size as f64 / i.size.max(1) as f64), self.t("menos", "less"))),
                };
                let middle = match &i.state {
                    State::Done { size, .. } => format!("{} → {}", self.size(i.size), self.size(*size)),
                    State::Failed(p) => self.reason(p),
                    _ => self.size(i.size),
                };
                // the reason of an error needs more room than two sizes
                let wide = if matches!(i.state, State::Failed(_)) { 300.0 } else { 170.0 };
                let (l, r) = (rect.left(), rect.right() - 8.0);
                let cell = |a: f32, b: f32| egui::Rect::from_min_max([a, rect.top()].into(), [b.max(a), rect.bottom()].into());
                let put = |ui: &mut Ui, rect, text: &str, c| { ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)), |ui| ui.add(egui::Label::new(RichText::new(text).color(c).size(14.0)).truncate().selectable(false))); };
                let c = egui::pos2(l + 9.0, rect.center().y);
                let line = |ui: &Ui, points: &[[f32; 2]]| { ui.painter().line(points.iter().map(|p| c + egui::Vec2::from(*p)).collect(), Stroke::new(2.0, color)); };
                match &i.state {
                    State::Waiting => {}
                    State::Working => { ui.put(egui::Rect::from_center_size(c, [14.0, 14.0].into()), egui::Spinner::new().size(14.0).color(BLUE)); }
                    State::Done { .. } => line(ui, &[[-5.0, 0.0], [-1.5, 4.0], [5.0, -4.5]]),
                    State::Skipped => line(ui, &[[-5.0, 0.0], [5.0, 0.0]]),
                    State::Failed(_) => { line(ui, &[[-4.0, -4.0], [4.0, 4.0]]); line(ui, &[[-4.0, 4.0], [4.0, -4.0]]); }
                }
                put(ui, cell(l + 28.0, r - 110.0 - wide - 10.0), &i.rel.to_string_lossy(), INK);
                put(ui, cell(r - 110.0 - wide, r - 118.0), &middle, if matches!(i.state, State::Failed(_)) { RED } else { GRAY });
                put(ui, cell(r - 110.0, r), &status, color);
                resp.on_hover_ui(|ui| {
                    ui.label(i.path.to_string_lossy());
                    match &i.state {
                        State::Done { out, checked, .. } => {
                            ui.label(format!("→ {}", out.display()));
                            if !checked { ui.label(self.t("Este formato antiguo no guarda con qué comprobar el resultado.", "This old format carries nothing to check the result with.")); }
                        }
                        State::Failed(p) => { ui.colored_label(RED, self.reason(p)); }
                        _ => {}
                    }
                });
            }
        });
    }

    fn bottom(&mut self, ui: &mut Ui) {
        let idle = self.running.is_none();
        ui.add_enabled_ui(idle, |ui| {
            let mut row = |name: &str, f: &mut dyn FnMut(&mut Ui)| ui.horizontal(|ui| {
                ui.set_min_height(28.0);
                ui.allocate_ui_with_layout([86.0, 28.0].into(), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(86.0); ui.colored_label(GRAY, name); });
                f(ui);
            });
            if self.mode == Mode::Compress {
                let (title, fast, max) = (self.t("Nivel", "Level"), self.t("Normal (recomendado)", "Normal (recommended)"), self.t("Máximo, algo más pequeño y más lento", "Maximum, a little smaller and slower"));
                row(title, &mut |ui| { ui.radio_value(&mut self.level, Level::Fast, fast); ui.add_space(8.0); ui.radio_value(&mut self.level, Level::Max, max); });
            }
            row(self.t("Guardar en", "Save in"), &mut |ui| {
                if ui.radio(self.folder.is_none(), self.t("La misma carpeta", "The same folder")).clicked() { self.folder = None; }
                ui.add_space(8.0);
                let text = self.folder.as_ref().map_or_else(|| self.t("Otra carpeta…", "Another folder…").into(), |f| f.display().to_string());
                let r = ui.add(egui::RadioButton::new(self.folder.is_some(), egui::WidgetText::from(text)));
                if r.clicked() { if let Some(f) = rfd::FileDialog::new().pick_folder() { self.folder = Some(f); } }
            });
        });
        ui.add_space(10.0);
        let (mut total, mut done) = (0, 0);
        for i in self.list() { total += i.size.max(1); if !matches!(i.state, State::Waiting | State::Working) { done += i.size.max(1); } }
        let (bar, _) = ui.allocate_exact_size([ui.available_width(), 6.0].into(), Sense::hover());
        ui.painter().rect_filled(bar, 3.0, Color32::from_rgb(229, 231, 234));
        if done > 0 { ui.painter().rect_filled(egui::Rect::from_min_size(bar.min, [bar.width() * done as f32 / total as f32, 6.0].into()), 3.0, BLUE); }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let n = self.waiting();
            let last = self.list().iter().rev().find_map(|i| match &i.state { State::Done { out, .. } => out.parent().map(PathBuf::from), _ => None });
            let open = idle && n == 0 && last.is_some();
            let text = if !idle { self.t("Cancelar", "Cancel").into() } else if open { self.t("Abrir carpeta", "Open folder").into() } else {
                let verb = match self.mode { Mode::Compress => self.t("Comprimir", "Compress"), Mode::Decompress => self.t("Descomprimir", "Decompress") };
                if n == 0 { verb.to_string() } else { format!("{verb} {}", self.files(n)) }
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(BLUE).stroke(Stroke::NONE).min_size([170.0, 38.0].into())).clicked() {
                    if !idle { self.cancel(); }
                    else if open { show_folder(self.folder.as_deref().or(last.as_deref()).expect("there is a result")); }
                    else if n > 0 { self.start(&ui.ctx().clone(), None); }
                    else { self.message = Some(self.t("Añade primero algún archivo.", "Add some files first.").into()); }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let m = self.message.clone().unwrap_or_else(|| match self.mode { Mode::Compress => self.t("Tus originales no se borran.", "Your originals are not deleted."), Mode::Decompress => self.t("Tus archivos .fzip no se borran.", "Your .fzip files are not deleted.") }.into());
                    ui.add(egui::Label::new(RichText::new(m).color(GRAY)).wrap());
                });
            });
        });
    }

    fn question(&mut self, ctx: &egui::Context) {
        let Some(ask) = self.ask.take() else { return };
        let mut answer = None; // the index of the button
        let (title, text, options) = match &ask {
            Ask::Existing(n) => (
                self.t("Ya existen algunos resultados", "Some results already exist").to_string(),
                match (self.spanish, *n) { (true, 1) => "1 archivo ya existe en la carpeta de destino.".into(), (true, n) => format!("{n} archivos ya existen en la carpeta de destino."), (_, 1) => "1 file already exists in the destination folder.".into(), (_, n) => format!("{n} files already exist in the destination folder.") },
                vec![self.t("Saltarlos", "Skip them"), self.t("Guardar con otro nombre", "Save with another name"), self.t("Reemplazarlos", "Replace them")],
            ),
            Ask::Mixed(f) => {
                let c = f.iter().filter(|(k, _)| *k == Mode::Compress).count();
                (self.t("¿Qué quieres hacer?", "What do you want to do?").to_string(), format!("{} FITS, {} .fzip", c, f.len() - c), vec![self.t("Comprimir los FITS", "Compress the FITS files"), self.t("Descomprimir los .fzip", "Decompress the .fzip files")])
            }
        };
        let cancel = options.len();
        let frame = egui::Frame::new().fill(Color32::WHITE).stroke(Stroke::new(1.0, EDGE)).corner_radius(10).inner_margin(18);
        egui::Modal::new(egui::Id::unique("question")).frame(frame).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new(title).size(17.0).strong()); ui.add_space(4.0); ui.label(text); ui.add_space(10.0);
            for (i, o) in options.into_iter().chain([self.t("Cancelar", "Cancel")]).enumerate() {
                if ui.add_sized([340.0, 32.0], egui::Button::new(o)).clicked() { answer = Some(i); }
            }
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) { answer = Some(cancel); }
        match (answer, ask) {
            (None, ask) => self.ask = Some(ask),
            (Some(i), Ask::Existing(_)) if i < cancel => self.start(ctx, Some([Existing::Skip, Existing::Rename, Existing::Replace][i])),
            (Some(i), Ask::Mixed(f)) if i < cancel => self.append(f, [Mode::Compress, Mode::Decompress][i]),
            _ => {}
        }
        if answer.is_some() { ctx.request_repaint(); }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive();
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        self.add(&ctx, dropped, None);
        // Closing lets the current file finish; asking again closes at once.
        if ctx.input(|i| i.viewport().close_requested()) && self.running.is_some() && !self.closing { self.closing = true; self.cancel(); ctx.send_viewport_cmd(ViewportCommand::CancelClose); }
        if self.closing && self.running.is_none() { ctx.send_viewport_cmd(ViewportCommand::Close); }
        let frame = egui::Frame::new().fill(Color32::WHITE);
        egui::Panel::top("top").frame(frame.inner_margin(egui::Margin { left: 20, right: 20, top: 18, bottom: 8 })).show_separator_line(false).show(ui, |ui| self.top(ui));
        egui::Panel::bottom("bottom").frame(frame.inner_margin(egui::Margin { left: 20, right: 20, top: 10, bottom: 16 })).show(ui, |ui| self.bottom(ui));
        egui::CentralPanel::default().frame(frame.inner_margin(egui::Margin::symmetric(20, 0))).show(ui, |ui| self.rows(ui));
        self.question(&ctx);
    }
}

fn show_folder(p: &Path) {
    let program = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let _ = Command::new(program).arg(p).spawn();
}

fn style(ctx: &egui::Context) {
    // The font of Windows, if it is there; the built-in ones complete it.
    if let Ok(f) = std::fs::read(Path::new(&std::env::var_os("WINDIR").unwrap_or_default()).join("Fonts/segoeui.ttf")) {
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert("system".into(), Arc::new(FontData::from_owned(f)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "system".into());
        ctx.set_fonts(fonts);
    }
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|s| {
        for (k, size) in [(TextStyle::Body, 15.0), (TextStyle::Button, 15.0), (TextStyle::Small, 13.0)] { s.text_styles.insert(k, FontId::proportional(size)); }
        s.spacing.button_padding = [14.0, 5.0].into();
        s.spacing.item_spacing = [10.0, 6.0].into();
        let v = &mut s.visuals;
        v.override_text_color = None;
        v.window_fill = Color32::WHITE;
        v.selection.bg_fill = Color32::from_rgb(200, 222, 245);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] { w.corner_radius = 6.into(); w.expansion = 0.0; w.fg_stroke = Stroke::new(1.5, INK); w.bg_stroke = Stroke::new(1.0, EDGE); }
        v.widgets.inactive.weak_bg_fill = Color32::WHITE;
        v.widgets.inactive.bg_fill = Color32::WHITE;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, BLUE);
        v.widgets.noninteractive.fg_stroke.color = INK;
    });
}

fn main() {
    let spanish = sys_locale::get_locale().is_some_and(|l| l.to_lowercase().starts_with("es"));
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon.png")).expect("the icon is valid");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("fitszip").with_inner_size([700.0, 640.0]).with_min_inner_size([620.0, 520.0]).with_icon(icon),
        ..Default::default()
    };
    // Files dropped on the icon of the program, or opened with it, arrive as arguments.
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let r = eframe::run_native("fitszip", options, Box::new(move |cc| {
        style(&cc.egui_ctx);
        let mut app = App::new(spanish);
        app.add(&cc.egui_ctx, files, None);
        Ok(Box::new(app))
    }));
    if let Err(e) = r { rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("fitszip").set_description(e.to_string()).show(); }
}
