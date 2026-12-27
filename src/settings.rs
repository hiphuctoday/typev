//! The settings window, run as its own process with `typev --settings`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, Layout, Rect, RichText, Role, Sense, Vec2, WidgetInfo, pos2, vec2,
};

use crate::apps::{self, RunningApp};
use crate::config::{self, Config};
use crate::engine::{Method, ToneStyle};
use crate::hotkey::Hotkey;
use crate::icon::{self, Look};
use crate::update::{self, Release};
use crate::{app_icon, tray, widgets};

pub const TITLE: &str = "typev settings";
const REFRESH: Duration = Duration::from_millis(1000);
const ROW: f32 = 48.0;
const PICTURE: f32 = 28.0;

pub fn run() -> eframe::Result {
    let icon = egui::IconData {
        rgba: icon::rgba(Look::Vietnamese),
        width: icon::SIZE as u32,
        height: icon::SIZE as u32,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([500.0, 640.0])
            .with_min_inner_size([420.0, 440.0])
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(|cc| {
            widgets::install(&cc.egui_ctx);
            Ok(Box::new(Settings::new()))
        }),
    )
}

struct Settings {
    path: PathBuf,
    config: Config,
    running: Vec<RunningApp>,
    /// Icons by lowercase program name; `None` when an app has none.
    icons: HashMap<String, Option<egui::TextureHandle>>,
    refreshed: Instant,
    /// The "Add an app" dialog is open.
    adding: bool,
    search: String,
    error: Option<String>,
    update: Update,
}

/// What the "Updates" card is doing.
enum Update {
    Idle,
    Checking(Receiver<Result<Option<Release>, String>>),
    UpToDate,
    Available(Release),
    /// The installer closes this window when it starts.
    Installing(Receiver<Result<(), String>>),
    Failed(String),
}

/// Runs slow work on a thread and wakes the window when it is done.
fn in_background<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (sender, receiver) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = sender.send(work());
        ctx.request_repaint();
    });
    receiver
}

/// `Game.exe` is shown as `Game`.
fn display_name(exe: &str) -> &str {
    match exe.len().checked_sub(4).and_then(|at| exe.split_at_checked(at)) {
        Some((name, end)) if !name.is_empty() && end.eq_ignore_ascii_case(".exe") => name,
        _ => exe,
    }
}

impl Settings {
    fn new() -> Self {
        let mut s = Self {
            path: config::path(),
            config: Config::default(),
            running: Vec::new(),
            icons: HashMap::new(),
            refreshed: Instant::now(),
            adding: false,
            search: String::new(),
            error: None,
            update: Update::Idle,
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

    fn load_icons(&mut self, ctx: &egui::Context) {
        for app in &self.running {
            self.icons.entry(app.exe.to_lowercase()).or_insert_with(|| {
                let p = app_icon::load(&app.path)?;
                let image = egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba);
                Some(ctx.load_texture(&app.exe, image, egui::TextureOptions::LINEAR))
            });
        }
    }

    fn icon(&self, exe: &str) -> Option<&egui::TextureHandle> {
        self.icons.get(&exe.to_lowercase())?.as_ref()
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
        widgets::card(ui, |ui| {
            let state = if new.vietnamese { "On" } else { "Off" };
            let hotkey = new.hotkey.label();
            let detail = match (new.remember_apps, new.hotkey) {
                (true, Hotkey::Off) => format!("{state} until you switch an app from the tray."),
                (true, _) => format!("{state} until you press {hotkey} in an app."),
                (false, Hotkey::Off) => format!("{state}. Click the tray icon to switch."),
                (false, _) => format!("{state}. Press {hotkey} to switch."),
            };
            widgets::setting(ui, "Vietnamese typing", &detail, |ui| {
                widgets::toggle(ui, &mut new.vietnamese, "Vietnamese typing");
            });
            widgets::divider(ui);
            widgets::setting(ui, "Hotkey", "Turns Vietnamese on and off.", |ui| {
                let options = Hotkey::ALL.map(|h| (h, h.label()));
                widgets::dropdown(ui, "Hotkey", &mut new.hotkey, &options);
            });
            widgets::divider(ui);
            let detail = "Each app keeps its own on or off.";
            widgets::setting(ui, "Remember for each app", detail, |ui| {
                widgets::toggle(ui, &mut new.remember_apps, "Remember for each app");
            });
            widgets::divider(ui);
            let example = match new.method {
                Method::Telex => "tieengs Vieetj → tiếng Việt",
                Method::Vni => "tie6ng1 Vie6t5 → tiếng Việt",
            };
            widgets::setting(ui, "Typing method", example, |ui| {
                let options = [(Method::Telex, "Telex"), (Method::Vni, "VNI")];
                widgets::selector(ui, "Typing method", &mut new.method, &options);
            });
            widgets::divider(ui);
            widgets::setting(ui, "Tone position", "Where the mark goes in oa, oe, uy", |ui| {
                let options = [(ToneStyle::Traditional, "hòa"), (ToneStyle::Modern, "hoà")];
                widgets::selector(ui, "Tone position", &mut new.tone_style, &options);
            });
        });
        if new != self.config {
            self.save(|c| {
                c.vietnamese = new.vietnamese;
                c.method = new.method;
                c.tone_style = new.tone_style;
                c.hotkey = new.hotkey;
                if c.remember_apps != new.remember_apps {
                    c.set_remember_apps(new.remember_apps);
                }
            });
        }
    }

    fn off_list(&mut self, ui: &mut egui::Ui) {
        let p = widgets::palette(ui);
        let mut remove = None;
        widgets::card(ui, |ui| {
            let detail = "typev steps aside while one of these is in front.";
            widgets::setting(ui, "Turned off in", detail, |ui| {
                if widgets::button(ui, "Add app", true).clicked() {
                    self.adding = true;
                    self.search.clear();
                }
            });
            widgets::divider(ui);
            ui.spacing_mut().item_spacing.y = 0.0;
            if self.config.off_apps.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(18.0);
                    ui.label(RichText::new("No apps yet").font(widgets::semibold(14.0)));
                    ui.add_space(2.0);
                    ui.label(RichText::new("Add a game to keep its keys untouched.").color(p.weak));
                    ui.add_space(14.0);
                });
            }
            for exe in &self.config.off_apps {
                let (rect, row) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                row.widget_info(|| WidgetInfo::labeled(Role::Label, true, exe));
                self.draw_app(ui, rect, exe, exe, 40.0);
                let at = pos2(rect.right() - 16.0, rect.center().y);
                let button = Rect::from_center_size(at, Vec2::splat(30.0));
                let id = ui.scope_id().with(("remove", exe));
                if widgets::close_button(ui, button, id, &format!("Remove {exe}")).clicked() {
                    remove = Some(exe.clone());
                }
            }
        });
        if let Some(exe) = remove {
            self.save(|c| c.set_off(&exe, false));
        }
    }

    fn updates(&mut self, ui: &mut egui::Ui) {
        let next = match &self.update {
            Update::Checking(result) => result.try_recv().ok().map(|r| match r {
                Ok(Some(release)) => Update::Available(release),
                Ok(None) => Update::UpToDate,
                Err(e) => Update::Failed(e),
            }),
            Update::Installing(result) => {
                result.try_recv().ok().and_then(|r| r.err()).map(Update::Failed)
            }
            _ => None,
        };
        if let Some(next) = next {
            self.update = next;
        }

        let mut auto = self.config.auto_update;
        widgets::card(ui, |ui| {
            let version = concat!("Version ", env!("CARGO_PKG_VERSION"));
            if !update::is_installed() {
                let detail = "Only a copy set up with the installer can update itself.";
                widgets::setting(ui, version, detail, |_| {});
                return;
            }
            let detail = "Installed while you are away from the keyboard.";
            widgets::setting(ui, "Update automatically", detail, |ui| {
                widgets::toggle(ui, &mut auto, "Update automatically");
            });
            widgets::divider(ui);
            let detail = match &self.update {
                Update::Idle => "Updates come from GitHub.".to_owned(),
                Update::Checking(_) => "Checking…".to_owned(),
                Update::UpToDate => "You have the latest version.".to_owned(),
                Update::Available(r) => format!("Version {} is available.", r.version),
                Update::Installing(_) => "Installing. typev will restart.".to_owned(),
                Update::Failed(e) => format!("Update failed: {e}"),
            };
            widgets::setting(ui, version, &detail, |ui| match &self.update {
                Update::Checking(_) | Update::Installing(_) => {
                    ui.spinner();
                }
                Update::Available(release) => {
                    if widgets::button(ui, "Install", true).clicked() {
                        let release = release.clone();
                        self.update = Update::Installing(in_background(ui.ctx(), move || {
                            update::install(&update::download(&release)?)
                        }));
                    }
                }
                _ => {
                    if widgets::button(ui, "Check now", false).clicked() {
                        self.update = Update::Checking(in_background(ui.ctx(), update::check));
                    }
                }
            });
        });
        if auto != self.config.auto_update {
            self.save(|c| c.auto_update = auto);
        }
    }

    /// Icon, name and one line of detail, leaving `reserve` free on the right.
    fn draw_app(&self, ui: &egui::Ui, rect: Rect, exe: &str, detail: &str, reserve: f32) {
        let p = widgets::palette(ui);
        let center = pos2(rect.left() + PICTURE / 2.0, rect.center().y);
        let picture = Rect::from_center_size(center, Vec2::splat(PICTURE));
        widgets::app_picture(ui, picture, self.icon(exe), exe);
        let x = picture.right() + 12.0;
        let width = rect.right() - reserve - x;
        let y = rect.center().y;
        widgets::line(ui, x, y - 9.0, width, display_name(exe), widgets::semibold(14.0), p.text);
        widgets::line(ui, x, y + 9.0, width, detail, egui::FontId::proportional(12.5), p.weak);
    }

    fn add_dialog(&mut self, ctx: &egui::Context) {
        let window = ctx.content_rect().size();
        let p = if ctx.theme() == egui::Theme::Dark { 150 } else { 90 };
        let frame = egui::Frame::new().corner_radius(14).inner_margin(20);
        let mut add = None;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("add-app"))
            .backdrop_color(Color32::from_black_alpha(p))
            .frame(frame.fill(ctx.global_style().visuals.window_fill))
            .show(ctx, |ui| {
                ui.set_width((window.x - 88.0).min(400.0));
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Add an app").font(widgets::semibold(18.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                        let id = ui.scope_id().with("close");
                        close = widgets::close_button(ui, rect, id, "Close").clicked();
                    });
                });
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search running apps")
                        .margin(egui::Margin::symmetric(12, 9))
                        .desired_width(f32::INFINITY),
                );
                // Ready to type as soon as the dialog opens.
                if ui.memory(|m| m.focused().is_none()) {
                    search.request_focus();
                }
                ui.add_space(4.0);
                let height = (window.y - 270.0).clamp(ROW * 2.0, ROW * 7.0);
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| add = self.running_apps(ui));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.set_min_height(34.0);
                    let weak = widgets::palette(ui).weak;
                    ui.label(RichText::new("Not running?").color(weak));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, "Browse for .exe…", false).clicked()
                            && let Some(file) =
                                rfd::FileDialog::new().add_filter("Programs", &["exe"]).pick_file()
                        {
                            add = file.file_name().map(|n| n.to_string_lossy().into_owned());
                        }
                    });
                });
            });
        if let Some(exe) = add {
            self.save(|c| c.set_off(&exe, true));
            close = true;
        }
        if close || modal.should_close() {
            self.adding = false;
        }
    }

    /// Rows to pick from; returns the one clicked.
    fn running_apps(&self, ui: &mut egui::Ui) -> Option<String> {
        let p = widgets::palette(ui);
        let search = self.search.trim().to_lowercase();
        let mut picked = None;
        let mut empty = true;
        ui.spacing_mut().item_spacing.y = 0.0;
        for app in &self.running {
            let hit = app.exe.to_lowercase().contains(&search)
                || app.title.to_lowercase().contains(&search);
            if !hit || self.config.is_off(&app.exe) {
                continue;
            }
            empty = false;
            let (rect, row) =
                ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
            let name = format!("Add {}", app.exe);
            row.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
            if row.hovered() || row.has_focus() {
                ui.painter().rect_filled(rect, 8, p.control);
            }
            self.draw_app(ui, rect.shrink2(vec2(10.0, 0.0)), &app.exe, &app.title, 0.0);
            if row.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                picked = Some(app.exe.clone());
            }
        }
        if empty {
            ui.vertical_centered(|ui| {
                ui.add_space(28.0);
                ui.label(RichText::new("No matching apps are running.").color(p.weak));
            });
        }
        picked
    }
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.refreshed.elapsed() >= REFRESH {
            self.refresh();
        }
        self.load_icons(ui.ctx());
        ui.ctx().request_repaint_after(REFRESH);
        let background = egui::Frame::new().fill(widgets::palette(ui).background);
        egui::CentralPanel::default().frame(background).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                egui::Frame::new().inner_margin(20).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    if let Some(error) = &self.error {
                        let color = widgets::palette(ui).danger;
                        widgets::card(ui, |ui| ui.label(RichText::new(error).color(color)));
                    }
                    self.typing(ui);
                    self.off_list(ui);
                    self.updates(ui);
                });
            });
        });
        if self.adding {
            let ctx = ui.ctx().clone();
            self.add_dialog(&ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::display_name;

    #[test]
    fn hides_the_exe_ending() {
        assert_eq!(display_name("Game.EXE"), "Game");
        assert_eq!(display_name(".exe"), ".exe");
        assert_eq!(display_name("trò"), "trò");
    }
}
