#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clean;
mod scan;

use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, pos2, vec2, Align, Button, Color32, FontFamily, Frame, Layout, Margin, Rect, Response, RichText, Rounding,
    Sense, Stroke, TextStyle, TextureHandle, Ui,
};

use clean::{human, CleanMsg, Job, Mode, Options, Report};
use scan::{Cat, Install, Kind, ScanMsg};

const SITE: &str = "https://technoafandi.com/";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");
const WORDMARK_PNG: &[u8] = include_bytes!("../assets/wordmark.png");

/// Palette taken from the Techno Afandi logo: fez red, face yellow, charcoal.
mod theme {
    use eframe::egui::Color32;
    pub const BG: Color32 = Color32::from_rgb(15, 15, 21);
    pub const PANEL: Color32 = Color32::from_rgb(22, 22, 31);
    pub const CARD: Color32 = Color32::from_rgb(28, 28, 40);
    pub const CARD_HI: Color32 = Color32::from_rgb(38, 38, 54);
    pub const LINE: Color32 = Color32::from_rgb(44, 44, 60);
    pub const TEXT: Color32 = Color32::from_rgb(234, 234, 242);
    pub const WEAK: Color32 = Color32::from_rgb(148, 148, 170);
    pub const RED: Color32 = Color32::from_rgb(204, 34, 50);
    pub const YELLOW: Color32 = Color32::from_rgb(255, 216, 31);
    pub const GREEN: Color32 = Color32::from_rgb(46, 204, 113);
    pub const BLUE: Color32 = Color32::from_rgb(59, 167, 255);
    pub const ORANGE: Color32 = Color32::from_rgb(255, 138, 31);
    pub const PINK: Color32 = Color32::from_rgb(255, 79, 139);
    pub const VIOLET: Color32 = Color32::from_rgb(179, 107, 255);
    pub const SLATE: Color32 = Color32::from_rgb(150, 150, 184);
}

fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

fn cat_color(c: Cat) -> Color32 {
    match c {
        Cat::Save => theme::GREEN,
        Cat::Settings => theme::BLUE,
        Cat::Cache => theme::ORANGE,
        Cat::Program => theme::SLATE,
        Cat::Protected => theme::VIOLET,
    }
}

fn kind_color(k: Kind) -> Color32 {
    match k {
        Kind::Profile => theme::BLUE,
        Kind::PortFolder => theme::ORANGE,
        Kind::GameData => theme::VIOLET,
    }
}

fn mode_color(m: Mode) -> Color32 {
    match m {
        Mode::Keep => theme::SLATE,
        Mode::CacheOnly => theme::ORANGE,
        Mode::KeepSaves => theme::PINK,
        Mode::All => theme::RED,
    }
}

fn mode_short(m: Mode, k: Kind) -> &'static str {
    match (m, k) {
        (Mode::Keep, _) => "Keep",
        (Mode::CacheOnly, _) => "Cache only",
        (Mode::KeepSaves, _) => "Keep saves only",
        (Mode::All, Kind::GameData) => "Delete all port data",
        (Mode::All, _) => "Delete everything",
    }
}

fn open_url(url: &str) {
    let _ = std::process::Command::new("explorer").arg(url).spawn();
}

fn load_tex(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let img = image::load_from_memory(bytes).expect("embedded image").to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    ctx.load_texture(name, ci, egui::TextureOptions::LINEAR)
}

fn setup_style(ctx: &egui::Context) {
    // Segoe UI when available (always on Windows), egui's built-ins as fallback for symbols.
    let mut fonts = egui::FontDefinitions::default();
    let read = |f: &str| std::fs::read(format!("C:\\Windows\\Fonts\\{f}")).ok();
    if let Some(b) = read("segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), egui::FontData::from_owned(b));
        fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "segoe".into());
    }
    let mut bold_chain = Vec::new();
    if let Some(b) = read("segoeuib.ttf").or_else(|| read("seguisb.ttf")) {
        fonts.font_data.insert("segoe_bold".into(), egui::FontData::from_owned(b));
        bold_chain.push("segoe_bold".to_string());
    }
    bold_chain.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts.families.insert(bold(), bold_chain);
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = theme::BG;
    v.window_fill = theme::PANEL;
    v.extreme_bg_color = Color32::from_rgb(10, 10, 15);
    v.faint_bg_color = theme::CARD;
    v.override_text_color = Some(theme::TEXT);
    v.hyperlink_color = theme::YELLOW;
    v.selection.bg_fill = theme::RED;
    v.selection.stroke = Stroke::new(1.0_f32, theme::YELLOW);
    v.window_rounding = Rounding::same(14.0);
    v.window_stroke = Stroke::new(1.0_f32, theme::RED.gamma_multiply(0.7));
    v.window_shadow.color = Color32::from_black_alpha(160);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, theme::LINE);
    for (w, fill) in [
        (&mut v.widgets.inactive, theme::CARD_HI),
        (&mut v.widgets.hovered, Color32::from_rgb(52, 52, 72)),
        (&mut v.widgets.active, Color32::from_rgb(66, 66, 90)),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.rounding = Rounding::same(8.0);
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, theme::YELLOW.gamma_multiply(0.7));
    v.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, theme::TEXT);
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size.y = 24.0;
        use egui::FontId;
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
        s.text_styles.insert(TextStyle::Heading, FontId::new(22.0, bold()));
    });
}

// ------------------------------------------------------------------ drawing helpers

fn h_gradient(painter: &egui::Painter, rect: Rect, stops: &[Color32]) {
    let mut mesh = egui::Mesh::default();
    let n = stops.len();
    for (i, c) in stops.iter().enumerate() {
        let x = rect.left() + rect.width() * i as f32 / (n - 1) as f32;
        mesh.colored_vertex(pos2(x, rect.top()), *c);
        mesh.colored_vertex(pos2(x, rect.bottom()), *c);
    }
    for i in 0..(n as u32 - 1) {
        let b = i * 2;
        mesh.add_triangle(b, b + 1, b + 2);
        mesh.add_triangle(b + 1, b + 3, b + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.5, color);
}

fn on_color(c: Color32) -> Color32 {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if l > 150.0 { theme::BG } else { Color32::WHITE }
}

/// Rounded pill button; filled with `color` when selected.
fn lighten(c: Color32, t: f32) -> Color32 {
    let f = |v: u8| (v as f32 + (255.0 - v as f32) * t) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

fn chip(ui: &mut Ui, selected: bool, enabled: bool, text: impl Into<String>, color: Color32) -> Response {
    let text = text.into();
    let (fill, fg, stroke) = if selected {
        (color, on_color(color), color)
    } else {
        // Unselected text is a lighter tint of the chip color so red/pink stay readable on dark.
        let tint = if color == theme::SLATE { theme::TEXT } else { lighten(color, 0.35) };
        (theme::CARD_HI, tint, color.gamma_multiply(0.55))
    };
    let mut rt = RichText::new(text).size(13.0).color(fg);
    if selected {
        rt = rt.family(bold());
    }
    ui.add_enabled(
        enabled,
        Button::new(rt).fill(fill).stroke(Stroke::new(1.0_f32, stroke)).rounding(14.0).min_size(vec2(0.0, 28.0)),
    )
}

fn primary_button(text: &str, fill: Color32, min: egui::Vec2) -> Button<'static> {
    Button::new(RichText::new(text.to_string()).family(bold()).size(15.0).color(on_color(fill)))
        .fill(fill)
        .rounding(9.0)
        .min_size(min)
}

fn size_bar(ui: &mut Ui, inst: &Install) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 12.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 6.0, Color32::from_rgb(12, 12, 18));
    let total = inst.total().max(1) as f32;
    let mut x = rect.left();
    for c in Cat::ALL {
        let frac = inst.size_of(c) as f32 / total;
        if frac <= 0.0 {
            continue;
        }
        let w = (rect.width() * frac).max(3.0);
        let seg = Rect::from_min_max(pos2(x, rect.top()), pos2((x + w).min(rect.right()), rect.bottom()));
        p.rect_filled(seg, 6.0, cat_color(c));
        x = seg.right();
    }
}

fn legend(ui: &mut Ui, inst: &Install) {
    ui.horizontal_wrapped(|ui| {
        for c in Cat::ALL {
            let s = inst.size_of(c);
            if s == 0 && !(c == Cat::Save && inst.entries.iter().any(|e| e.cat == Cat::Save)) {
                continue;
            }
            dot(ui, cat_color(c));
            ui.label(RichText::new(c.label()).size(12.5).color(theme::WEAK));
            ui.label(RichText::new(human(s)).size(12.5).family(bold()).color(cat_color(c)));
            ui.add_space(10.0);
        }
    });
}

fn stat_tile(ui: &mut Ui, title: &str, value: String, sub: &str, color: Color32) {
    let resp = Frame::none()
        .fill(theme::CARD)
        .rounding(12.0)
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.35)))
        .inner_margin(Margin { left: 16.0, right: 12.0, top: 10.0, bottom: 10.0 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(11.5).family(bold()).color(theme::WEAK));
            ui.label(RichText::new(value).size(24.0).family(bold()).color(color));
            ui.label(RichText::new(sub).size(11.5).color(theme::WEAK));
        });
    let r = resp.response.rect;
    ui.painter().rect_filled(
        Rect::from_min_size(r.min, vec2(4.0, r.height())),
        Rounding { nw: 12.0, sw: 12.0, ne: 0.0, se: 0.0 },
        color,
    );
}

// ------------------------------------------------------------------ app

struct App {
    logo: TextureHandle,
    wordmark: TextureHandle,
    target: String,
    deep: bool,
    installs: Vec<Install>,
    modes: Vec<Mode>,
    scanned_once: bool,
    scan_rx: Option<Receiver<ScanMsg>>,
    status: String,
    error: Option<String>,
    clean_rx: Option<Receiver<CleanMsg>>,
    progress: (usize, usize, String),
    confirm: bool,
    about: bool,
    opts: Options,
    report: Option<Report>,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        setup_style(ctx);
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        App {
            logo: load_tex(ctx, "logo", LOGO_PNG),
            wordmark: load_tex(ctx, "wordmark", WORDMARK_PNG),
            target: drive,
            deep: false,
            installs: vec![],
            modes: vec![],
            scanned_once: false,
            scan_rx: None,
            status: String::new(),
            error: None,
            clean_rx: None,
            progress: (0, 0, String::new()),
            confirm: false,
            about: std::env::var_os("PORTCLEANER_SHOW_ABOUT").is_some(),
            opts: Options { backup_saves: true, recycle_bin: false },
            report: None,
        }
    }

    fn busy(&self) -> bool {
        self.scan_rx.is_some() || self.clean_rx.is_some()
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        let target = match scan::parse_target(&self.target) {
            Ok(t) => t,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        self.error = None;
        self.installs.clear();
        self.modes.clear();
        let (tx, rx) = channel();
        let deep = self.deep;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let r = std::panic::catch_unwind(move || scan::scan(target, deep, tx));
            if r.is_err() {
                let _ = tx2.send(ScanMsg::Error("Scan crashed unexpectedly.".into()));
            }
            ctx.request_repaint();
        });
        self.status = "Scanning…".into();
        self.scan_rx = Some(rx);
    }

    fn start_clean(&mut self, ctx: &egui::Context) {
        let jobs: Vec<Job> = self
            .installs
            .iter()
            .zip(&self.modes)
            .filter(|(_, m)| **m != Mode::Keep)
            .map(|(i, m)| Job { install: i.clone(), mode: *m })
            .collect();
        let (tx, rx) = channel();
        let opts = self.opts;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            clean::run(jobs, opts, tx);
            ctx.request_repaint();
        });
        self.progress = (0, 1, String::new());
        self.clean_rx = Some(rx);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.scan_rx {
            let mut finished = false;
            while let Ok(m) = rx.try_recv() {
                match m {
                    ScanMsg::Progress(s) => self.status = s,
                    ScanMsg::Done(list) => {
                        self.modes = vec![Mode::Keep; list.len()];
                        self.status = format!("Scan complete — {} item(s) found.", list.len());
                        self.installs = list;
                        finished = true;
                    }
                    ScanMsg::Error(e) => {
                        self.error = Some(e);
                        finished = true;
                    }
                }
            }
            if finished {
                self.scan_rx = None;
                self.scanned_once = true;
            }
        }
        if let Some(rx) = &self.clean_rx {
            let mut done = None;
            while let Ok(m) = rx.try_recv() {
                match m {
                    CleanMsg::Progress { done, total, current } => self.progress = (done, total, current),
                    CleanMsg::Done(r) => done = Some(r),
                }
            }
            if let Some(r) = done {
                self.clean_rx = None;
                self.report = Some(r);
                self.start_scan(ctx); // refresh numbers
            }
        }
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn total_freed(&self) -> u64 {
        self.installs.iter().zip(&self.modes).map(|(i, m)| m.freed(i)).sum()
    }

    // -------------------------------------------------------------- panels

    fn header(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header")
            .frame(Frame::none())
            .show_separator_line(false)
            .exact_height(96.0)
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter().clone();
                h_gradient(
                    &painter,
                    rect,
                    &[
                        Color32::from_rgb(158, 20, 36),
                        Color32::from_rgb(104, 16, 52),
                        Color32::from_rgb(44, 18, 60),
                        theme::BG,
                    ],
                );
                let line = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 3.0), rect.max);
                h_gradient(&painter, line, &[theme::YELLOW, theme::ORANGE.gamma_multiply(0.6), Color32::TRANSPARENT]);

                let inner = rect.shrink2(vec2(18.0, 10.0));
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(inner), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(70.0, 70.0)));
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.add_space(10.0);
                            ui.label(RichText::new("PORT CLEANER").family(bold()).size(30.0).color(Color32::WHITE));
                            ui.label(
                                RichText::new("Sweep away leftover caches, pipelines & ports of GTA VI launchers")
                                    .size(13.5)
                                    .color(theme::YELLOW),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let about = Button::new(RichText::new("About").color(Color32::WHITE))
                                .fill(Color32::from_black_alpha(110))
                                .stroke(Stroke::new(1.0_f32, Color32::from_white_alpha(40)))
                                .rounding(16.0)
                                .min_size(vec2(70.0, 30.0));
                            if ui.add(about).clicked() {
                                self.about = true;
                            }
                            let by = primary_button("by Techno Afandi", theme::YELLOW, vec2(0.0, 30.0)).rounding(16.0);
                            if ui.add(by).on_hover_text(SITE).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                open_url(SITE);
                            }
                        });
                    });
                });
            });
    }

    fn toolbar(&mut self, ctx: &egui::Context) {
        let busy = self.busy();
        egui::TopBottomPanel::top("toolbar")
            .frame(Frame::none().fill(theme::PANEL).inner_margin(Margin::symmetric(18.0, 12.0)))
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.label(RichText::new("DRIVE OR FOLDER TO SCAN").size(11.5).family(bold()).color(theme::WEAK));
                ui.horizontal(|ui| {
                    let te = egui::TextEdit::singleline(&mut self.target)
                        .desired_width(260.0)
                        .hint_text("C:    or    D:\\Games")
                        .margin(Margin::symmetric(10.0, 7.0));
                    let r = ui.add_enabled(!busy, te);
                    ui.add_space(4.0);
                    ui.add_enabled(!busy, egui::Checkbox::new(&mut self.deep, "Deep scan"))
                        .on_hover_text(
                            "Off: checks AppData, Saved Games, Documents, Downloads and Desktop (seconds).\n\
                             On: walks every folder of the drive (about 30 s for a full C:).\n\
                             Other drives and folders are always walked fully.",
                        );
                    ui.add_space(4.0);
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let scan = primary_button("🔍  SCAN", theme::YELLOW, vec2(120.0, 34.0));
                    if (ui.add_enabled(!busy, scan).clicked() || enter) && !busy {
                        self.start_scan(ctx);
                    }
                    if self.scan_rx.is_some() {
                        ui.add(egui::Spinner::new().size(20.0).color(theme::YELLOW));
                        ui.label(RichText::new(&self.status).size(12.5).color(theme::WEAK));
                    } else if !self.status.is_empty() {
                        ui.label(RichText::new(&self.status).size(12.5).color(theme::GREEN));
                    }
                });
                if let Some(e) = &self.error {
                    ui.label(RichText::new(format!("⚠ {e}")).color(theme::PINK));
                }
            });
    }

    fn credits(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("credits")
            .frame(Frame::none().fill(Color32::from_rgb(10, 10, 14)).inner_margin(Margin::symmetric(18.0, 6.0)))
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(20.0, 20.0)));
                    ui.label(RichText::new("Made by").size(12.5).color(theme::WEAK));
                    let name = ui
                        .add(egui::Label::new(RichText::new("Techno Afandi").size(12.5).family(bold()).color(theme::YELLOW)).sense(Sense::click()))
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if name.clicked() {
                        open_url(SITE);
                    }
                    ui.label(RichText::new("•").color(theme::RED));
                    if ui.link(RichText::new("technoafandi.com").size(12.5)).clicked() {
                        open_url(SITE);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format!("v{VERSION}")).size(12.0).color(theme::WEAK));
                    });
                });
            });
    }

    fn action_bar(&mut self, ctx: &egui::Context) {
        let busy = self.busy();
        egui::TopBottomPanel::bottom("actions")
            .frame(Frame::none().fill(theme::PANEL).inner_margin(Margin::symmetric(18.0, 10.0)))
            .show_separator_line(false)
            .show(ctx, |ui| {
                let top = ui.max_rect();
                let line = Rect::from_min_max(pos2(top.left() - 18.0, top.top() - 10.0), pos2(top.right() + 18.0, top.top() - 8.0));
                h_gradient(ui.painter(), line, &[theme::RED, theme::ORANGE, theme::YELLOW]);

                if self.clean_rx.is_some() {
                    let (d, t, cur) = &self.progress;
                    ui.label(RichText::new("Cleaning…").family(bold()).color(theme::YELLOW));
                    ui.add(
                        egui::ProgressBar::new((*d as f32 / (*t).max(1) as f32).min(1.0))
                            .show_percentage()
                            .fill(theme::RED)
                            .rounding(6.0),
                    );
                    ui.label(RichText::new(cur).size(12.0).color(theme::WEAK));
                    return;
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.checkbox(&mut self.opts.backup_saves, "Back up saves before \"Delete everything\"")
                            .on_hover_text("Copies saves to Documents\\PortCleaner Backups\\<date> first.");
                        ui.checkbox(&mut self.opts.recycle_bin, "Use Recycle Bin").on_hover_text(
                            "Slower, and does NOT free space until you empty the bin.\n\
                             Very large caches may be deleted permanently by Windows anyway.",
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let n = self.modes.iter().filter(|m| **m != Mode::Keep).count();
                        let btn = primary_button("🗑  CLEAN SELECTED", theme::RED, vec2(190.0, 40.0));
                        if ui.add_enabled(n > 0 && !busy, btn).clicked() {
                            self.confirm = true;
                        }
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                                ui.label(RichText::new(human(self.total_freed())).size(22.0).family(bold()).color(theme::YELLOW));
                                ui.label(RichText::new(format!("will be freed • {n} item(s) selected")).size(12.0).color(theme::WEAK));
                            });
                        });
                    });
                });
            });
    }

    fn empty_state(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.18).max(10.0));
            ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(130.0, 130.0)));
            ui.add_space(8.0);
            let (title, sub) = if self.scan_rx.is_some() {
                ("Scanning…", "Looking for victory, larp, vodka, foxhound, darner and friends.")
            } else if self.scanned_once {
                ("All clean!", "Nothing found here. Try Deep scan, or another drive.")
            } else {
                ("Ready to sweep", "Pick a drive (C, D, …) or a folder and hit SCAN.")
            };
            ui.label(RichText::new(title).size(26.0).family(bold()).color(Color32::WHITE));
            ui.label(RichText::new(sub).size(14.0).color(theme::WEAK));
            if self.scan_rx.is_some() {
                ui.add_space(8.0);
                ui.add(egui::Spinner::new().size(28.0).color(theme::YELLOW));
            }
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                let w = 3.0 * 170.0 + 2.0 * 8.0;
                ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                for (c, t, s) in [
                    (theme::GREEN, "Saves stay safe", "backed up before full delete"),
                    (theme::ORANGE, "Cache goes", "pipelines, shaders, logs"),
                    (theme::VIOLET, "Game untouched", "game files are protected"),
                ] {
                    Frame::none().fill(theme::CARD).rounding(10.0).stroke(Stroke::new(1.0_f32, c.gamma_multiply(0.4)))
                        .inner_margin(Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_width(150.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(t).family(bold()).color(c));
                                ui.label(RichText::new(s).size(12.0).color(theme::WEAK));
                            });
                        });
                }
            });
        });
    }

    fn results(&mut self, ui: &mut Ui) {
        let busy = self.busy();
        let total: u64 = self.installs.iter().map(|i| i.total()).sum();
        let cache: u64 = self.installs.iter().map(|i| i.size_of(Cat::Cache)).sum();
        let saves: u64 = self.installs.iter().map(|i| i.size_of(Cat::Save)).sum();
        let freed = self.total_freed();
        ui.columns(4, |c| {
            stat_tile(&mut c[0], "FOUND", format!("{}", self.installs.len()), "ports, launchers & leftovers", theme::YELLOW);
            stat_tile(&mut c[1], "TOTAL SIZE", human(total), "everything they use", theme::BLUE);
            stat_tile(&mut c[2], "CACHE", human(cache), "safe to delete", theme::ORANGE);
            stat_tile(&mut c[3], "SAVES", human(saves), "kept unless you say so", theme::GREEN);
        });
        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("SET ALL TO").size(11.5).family(bold()).color(theme::WEAK));
            for m in [Mode::Keep, Mode::CacheOnly, Mode::KeepSaves, Mode::All] {
                // Highlighted when every item that supports this mode uses it (others stay on Keep).
                let all_same = !self.modes.is_empty()
                    && self.installs.iter().zip(&self.modes).all(|(i, x)| {
                        *x == m || (*x == Mode::Keep && m != Mode::Keep && m.freed(i) == 0)
                    });
                if chip(ui, all_same, !busy, mode_short(m, Kind::Profile), mode_color(m)).clicked() {
                    for (i, mode) in self.installs.iter().zip(self.modes.iter_mut()) {
                        *mode = if m.freed(i) > 0 || m == Mode::Keep { m } else { Mode::Keep };
                    }
                }
            }
            if freed > 0 {
                ui.label(RichText::new(format!("→ frees {}", human(freed))).family(bold()).color(theme::YELLOW));
            }
        });
        ui.add_space(8.0);

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (idx, inst) in self.installs.iter().enumerate() {
                let mode = &mut self.modes[idx];
                card(ui, idx, inst, mode, busy);
                ui.add_space(8.0);
            }
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.about {
            let mut open = true;
            egui::Window::new(RichText::new("About").family(bold()))
                .collapsible(false)
                .resizable(false)
                .default_width(380.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(120.0, 120.0)));
                        ui.add(egui::Image::new(&self.wordmark).fit_to_exact_size(vec2(250.0, 51.0)));
                        ui.add_space(6.0);
                        ui.label(RichText::new("PORT CLEANER").family(bold()).size(22.0).color(Color32::WHITE));
                        ui.label(RichText::new(format!("version {VERSION}")).size(12.0).color(theme::WEAK));
                        ui.add_space(8.0);
                        ui.label(RichText::new("Created by Techno Afandi").size(15.0));
                        ui.add_space(6.0);
                        if ui.add(primary_button("Visit technoafandi.com", theme::YELLOW, vec2(220.0, 34.0))).clicked() {
                            open_url(SITE);
                        }
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("Finds GTA VI port & launcher leftovers and cleans their\nshader / pipeline caches while keeping your saves safe.")
                                .size(12.0)
                                .color(theme::WEAK),
                        );
                    });
                });
            if !open {
                self.about = false;
            }
        }

        if self.confirm {
            let mut open = true;
            let mut go = false;
            egui::Window::new(RichText::new("Confirm cleanup").family(bold()))
                .collapsible(false)
                .resizable(true)
                .default_width(580.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label("The following will be deleted:");
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for (i, m) in self.installs.iter().zip(&self.modes) {
                            if *m == Mode::Keep {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                dot(ui, mode_color(*m));
                                ui.label(RichText::new(&i.name).family(bold()));
                                ui.label(RichText::new(m.verb(i.kind)).size(12.5).color(mode_color(*m)));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(human(m.freed(i))).family(bold()).color(theme::YELLOW));
                                });
                            });
                            ui.label(RichText::new(format!("    {}", i.root.display())).size(11.5).color(theme::WEAK));
                            if *m == Mode::All && i.size_of(Cat::Save) > 0 {
                                let (note, c) = if self.opts.backup_saves {
                                    ("    ✔ saves will be backed up first", theme::GREEN)
                                } else {
                                    ("    ⚠ SAVES WILL BE LOST (backup is off)", theme::PINK)
                                };
                                ui.label(RichText::new(note).size(12.0).color(c));
                            }
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(human(self.total_freed())).size(20.0).family(bold()).color(theme::YELLOW));
                        ui.label(if self.opts.recycle_bin { "to the Recycle Bin" } else { "permanently — cannot be undone" });
                    });
                    ui.label(RichText::new("Close the game and all launchers first, or locked files will be skipped.").size(12.0).color(theme::WEAK));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.add(Button::new("Cancel").min_size(vec2(90.0, 34.0))).clicked() {
                            self.confirm = false;
                        }
                        if ui.add(primary_button("Yes, delete", theme::RED, vec2(130.0, 34.0))).clicked() {
                            go = true;
                        }
                    });
                });
            if !open {
                self.confirm = false;
            }
            if go {
                self.confirm = false;
                self.start_clean(ctx);
            }
        }

        if let Some(rep) = self.report.clone() {
            let mut open = true;
            egui::Window::new(RichText::new("Cleanup finished").family(bold()))
                .collapsible(false)
                .default_width(560.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(human(rep.freed)).size(36.0).family(bold()).color(theme::GREEN));
                        ui.label(RichText::new(format!("freed • {} item(s) removed", rep.removed)).color(theme::WEAK));
                    });
                    ui.add_space(6.0);
                    if let Some(b) = &rep.backup_dir {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Save backups: {}", b.display())).size(12.5));
                            if b.exists() && ui.small_button("Open folder").clicked() {
                                let _ = std::process::Command::new("explorer").arg(b).spawn();
                            }
                        });
                    }
                    if !rep.errors.is_empty() {
                        ui.label(
                            RichText::new(format!("{} item(s) could not be removed (in use or access denied):", rep.errors.len()))
                                .color(theme::PINK),
                        );
                        egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                            for e in &rep.errors {
                                ui.label(RichText::new(e).size(11.5).monospace());
                            }
                        });
                    }
                    ui.add_space(6.0);
                    ui.vertical_centered(|ui| {
                        if ui.add(primary_button("OK", theme::YELLOW, vec2(100.0, 32.0))).clicked() {
                            self.report = None;
                        }
                    });
                });
            if !open {
                self.report = None;
            }
        }
    }
}

fn card(ui: &mut Ui, idx: usize, inst: &Install, mode: &mut Mode, busy: bool) {
    let selected = *mode != Mode::Keep;
    let accent = kind_color(inst.kind);
    let stroke = if selected { Stroke::new(1.5_f32, mode_color(*mode)) } else { Stroke::new(1.0_f32, theme::LINE) };
    let resp = Frame::none()
        .fill(if selected { Color32::from_rgb(32, 28, 40) } else { theme::CARD })
        .rounding(12.0)
        .stroke(stroke)
        .inner_margin(Margin { left: 20.0, right: 14.0, top: 12.0, bottom: 10.0 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(&inst.name).family(bold()).size(17.0).color(Color32::WHITE));
                Frame::none()
                    .fill(accent.gamma_multiply(0.18))
                    .stroke(Stroke::new(1.0_f32, accent.gamma_multiply(0.6)))
                    .rounding(10.0)
                    .inner_margin(Margin::symmetric(8.0, 1.0))
                    .show(ui, |ui| {
                        ui.label(RichText::new(inst.kind.label()).size(11.5).family(bold()).color(accent));
                    });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(human(inst.total())).family(bold()).size(19.0).color(theme::YELLOW));
                });
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(inst.root.display().to_string()).monospace().size(11.5).color(theme::WEAK));
                if ui.small_button("Open folder").clicked() {
                    let _ = std::process::Command::new("explorer").arg(&inst.root).spawn();
                }
            });
            ui.label(RichText::new(format!("Detected: {}", inst.reason)).size(11.5).italics().color(theme::WEAK));
            ui.add_space(4.0);
            size_bar(ui, inst);
            ui.add_space(2.0);
            legend(ui, inst);
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                for m in [Mode::Keep, Mode::CacheOnly, Mode::KeepSaves, Mode::All] {
                    let f = m.freed(inst);
                    let enabled = !busy && (m == Mode::Keep || f > 0 || (m == Mode::All && inst.kind != Kind::GameData));
                    let label = if m == Mode::Keep { "Keep".to_string() } else { format!("{} · {}", mode_short(m, inst.kind), human(f)) };
                    if chip(ui, *mode == m, enabled, label, mode_color(m)).on_hover_text(m.verb(inst.kind)).clicked() {
                        *mode = m;
                    }
                }
            });
            egui::CollapsingHeader::new(RichText::new(format!("Details ({} items)", inst.entries.len())).size(12.5).color(theme::WEAK))
                .id_salt(("details", idx))
                .show(ui, |ui| {
                    let mut sorted: Vec<_> = inst.entries.iter().collect();
                    sorted.sort_by(|a, b| b.size.cmp(&a.size));
                    for e in sorted.iter().take(300) {
                        let rel = e.path.strip_prefix(&inst.root).unwrap_or(&e.path);
                        let del = mode.deletes(e.cat);
                        ui.horizontal(|ui| {
                            dot(ui, cat_color(e.cat));
                            ui.label(RichText::new(format!("{:>10}", human(e.size))).monospace().size(11.5).color(cat_color(e.cat)));
                            let mut t = RichText::new(format!("{}{}", rel.display(), if e.is_dir { "\\" } else { "" })).monospace().size(11.5);
                            if del {
                                t = t.strikethrough().color(Color32::from_rgb(255, 110, 110));
                            }
                            ui.label(t);
                        });
                    }
                    if sorted.len() > 300 {
                        ui.label(RichText::new(format!("… and {} more small items", sorted.len() - 300)).size(11.5).color(theme::WEAK));
                    }
                });
        });
    let r = resp.response.rect;
    ui.painter().rect_filled(
        Rect::from_min_size(r.min, vec2(5.0, r.height())),
        Rounding { nw: 12.0, sw: 12.0, ne: 0.0, se: 0.0 },
        accent,
    );
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        self.header(ctx);
        self.toolbar(ctx);
        self.credits(ctx);
        self.action_bar(ctx);
        egui::CentralPanel::default()
            .frame(Frame::none().fill(theme::BG).inner_margin(Margin::symmetric(18.0, 14.0)))
            .show(ctx, |ui| {
                if self.installs.is_empty() {
                    self.empty_state(ui);
                } else {
                    self.results(ui);
                }
            });
        self.dialogs(ctx);
    }
}

/// `port-cleaner.exe --list C: [--deep]` prints what a scan finds without touching anything.
fn list_mode(args: &[String]) {
    let target = args.get(2).map(String::as_str).unwrap_or("C:");
    let deep = args.iter().any(|a| a == "--deep");
    let target = match scan::parse_target(target) {
        Ok(t) => t,
        Err(e) => return eprintln!("{e}"),
    };
    let (tx, rx) = channel();
    std::thread::spawn(move || scan::scan(target, deep, tx));
    for m in rx {
        match m {
            ScanMsg::Progress(_) => {}
            ScanMsg::Error(e) => println!("error: {e}"),
            ScanMsg::Done(list) => {
                for i in &list {
                    println!("{:>10}  [{}] {}\n            why: {}", human(i.total()), i.kind.label(), i.root.display(), i.reason);
                    let parts: Vec<String> = Cat::ALL
                        .iter()
                        .filter(|c| i.size_of(**c) > 0)
                        .map(|c| format!("{} {}", c.label(), human(i.size_of(*c))))
                        .collect();
                    println!("            {}", parts.join(" | "));
                }
                let t: u64 = list.iter().map(|i| i.total()).sum();
                let c: u64 = list.iter().map(|i| i.size_of(Cat::Cache)).sum();
                println!("\n{} items, {} total, {} is cache", list.len(), human(t), human(c));
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--list") {
        list_mode(&args);
        return Ok(());
    }
    let icon = image::load_from_memory(LOGO_PNG).expect("embedded logo").to_rgba8();
    let icon = egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Port Cleaner — by Techno Afandi")
            .with_icon(Arc::new(icon))
            .with_inner_size([1060.0, 800.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native("Port Cleaner", options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))))
}
