//! The settings window, run as its own process with `typev --settings`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::config::{self, Config};
use crate::engine::{Method, ToneStyle};
use crate::icon::{self, Look};
use crate::{apps, tray};

pub const TITLE: &str = "typev settings";
const REFRESH: Duration = Duration::from_millis(1000);

pub fn run() -> eframe::Result {
    let icon = egui::IconData {
        rgba: icon::rgba(Look::Vietnamese),
        width: icon::SIZE as u32,
        height: icon::SIZE as u32,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([460.0, 600.0])
            .with_min_inner_size([360.0, 420.0])
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(|cc| {
            use_system_font(&cc.egui_ctx);
            Ok(Box::new(Settings::new()))
        }),
    )
}

/// egui's own font lacks many Vietnamese letters; Segoe UI has them all.
fn use_system_font(ctx: &egui::Context) {
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_owned());
    let Ok(bytes) = std::fs::read(format!(r"{windows}\Fonts\segoeui.ttf")) else { return };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("segoe".to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "segoe".to_owned());
    ctx.set_fonts(fonts);
}

struct Settings {
    path: PathBuf,
    config: Config,
    running: Vec<(String, String)>,
    refreshed: Instant,
    search: String,
    error: Option<String>,
}

impl Settings {
    fn new() -> Self {
        let mut s = Self {
            path: config::path(),
            config: Config::default(),
            running: Vec::new(),
            refreshed: Instant::now(),
            search: String::new(),
            error: None,
        };
        s.refresh();
        s
    }

    /// Picks up changes made from the tray, and newly started apps.
    fn refresh(&mut self) {
        match config::load(&self.path) {
            Ok(config) => self.config = config,
            Err(e) => self.error = Some(format!("Could not read the settings: {e}")),
        }
        self.running = apps::running();
        self.refreshed = Instant::now();
    }

    fn save(&mut self, change: impl FnOnce(&mut Config)) {
        match config::update(&self.path, change) {
            Ok(config) => {
                self.config = config;
                self.error = None;
                tray::notify_reload();
            }
            Err(e) => self.error = Some(format!("Could not save the settings: {e}")),
        }
    }

    fn typing(&mut self, ui: &mut egui::Ui) {
        let mut new = self.config.clone();
        ui.heading("Typing");
        ui.checkbox(&mut new.vietnamese, "Vietnamese on (Ctrl+Shift)");
        egui::Grid::new("typing").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label("Method");
            ui.horizontal(|ui| {
                ui.radio_value(&mut new.method, Method::Telex, "Telex");
                ui.radio_value(&mut new.method, Method::Vni, "VNI");
            });
            ui.end_row();
            ui.label("Tone position");
            ui.horizontal(|ui| {
                ui.radio_value(&mut new.tone_style, ToneStyle::Traditional, "hòa, thúy");
                ui.radio_value(&mut new.tone_style, ToneStyle::Modern, "hoà, thuý");
            });
            ui.end_row();
        });
        if new != self.config {
            self.save(|c| {
                c.vietnamese = new.vietnamese;
                c.method = new.method;
                c.tone_style = new.tone_style;
            });
        }
    }

    fn off_list(&mut self, ui: &mut egui::Ui) {
        ui.heading("Turned off in these apps");
        ui.label("typev removes its keyboard hook while one of these is in front.");
        ui.add_space(4.0);
        if self.config.off_apps.is_empty() {
            ui.weak("No apps yet. Add a game below.");
        }
        let mut remove = None;
        egui::ScrollArea::vertical().id_salt("off").max_height(150.0).show(ui, |ui| {
            for exe in &self.config.off_apps {
                ui.horizontal(|ui| {
                    if ui.button("Remove").clicked() {
                        remove = Some(exe.clone());
                    }
                    ui.label(exe);
                });
            }
        });
        if let Some(exe) = remove {
            self.save(|c| c.set_off(&exe, false));
        }
    }

    fn add_apps(&mut self, ui: &mut egui::Ui) {
        ui.heading("Add an app");
        let mut add = None;
        ui.horizontal(|ui| {
            if ui.button("Browse for .exe...").clicked()
                && let Some(file) =
                    rfd::FileDialog::new().add_filter("Programs", &["exe"]).pick_file()
            {
                add = file.file_name().map(|n| n.to_string_lossy().into_owned());
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search running apps")
                    .desired_width(f32::INFINITY),
            );
        });
        ui.add_space(4.0);
        let search = self.search.to_lowercase();
        egui::ScrollArea::vertical().id_salt("running").auto_shrink(false).show(ui, |ui| {
            for (exe, title) in &self.running {
                let hit = exe.to_lowercase().contains(&search)
                    || title.to_lowercase().contains(&search);
                if !hit || self.config.is_off(exe) {
                    continue;
                }
                ui.horizontal(|ui| {
                    if ui.button("Add").clicked() {
                        add = Some(exe.clone());
                    }
                    ui.label(exe);
                    ui.add(egui::Label::new(egui::RichText::new(title).weak()).truncate());
                });
            }
        });
        if let Some(exe) = add {
            self.save(|c| c.set_off(&exe, true));
        }
    }
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.refreshed.elapsed() >= REFRESH {
            self.refresh();
        }
        ui.ctx().request_repaint_after(REFRESH);
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            self.typing(ui);
            ui.separator();
            self.off_list(ui);
            ui.separator();
            self.add_apps(ui);
        });
    }
}
